use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{ensure, Context, Result};
use roxmltree::{Document, Node};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[path = "emit.rs"]
mod emit;

pub const SOFH_BYTES: usize = 6;
pub const MAX_FRAME_BYTES: usize = 64;
pub const ENCODING_TYPE: u16 = 0xEB50;
pub const KEY: &[u8] = b"fpga-sim-test-key";
pub const REASONS: &[&str] = &[
    "OK",
    "FRAME_LENGTH",
    "ENCODING",
    "SCHEMA",
    "TEMPLATE",
    "BLOCK_LENGTH",
    "AUTH",
    "EPOCH",
    "UNARMED",
    "DUPLICATE_SEQ",
    "STALE_SEQ",
    "GAP",
    "SEQ_EXHAUSTED",
    "KILLED",
    "FIELD",
    "DUPLICATE_ID",
    "UNKNOWN_ID",
    "INSTRUMENT",
    "QUANTITY",
    "PRICE",
    "OVERFLOW",
    "NOTIONAL",
    "RATE",
    "CAPACITY",
    "SETUP_SEQ",
    "SETUP_ACCEPTED",
    "RECOVERED",
];

const SBE_NS: &str = "http://fixprotocol.io/2016/sbe";
const PRIMITIVES: [(&str, usize); 4] = [("uint8", 1), ("uint16", 2), ("uint32", 4), ("uint64", 8)];
const HEADER: [&str; 4] = ["blockLength", "templateId", "schemaId", "version"];
type FieldSpec = (&'static str, &'static str);
const COMMON_FIELDS: [FieldSpec; 2] = [("epoch", "uint32"), ("sequence", "uint32")];
const TEMPLATES: [(&str, &[FieldSpec]); 4] = [
    ("Setup", &[("mac", "hmacSha256")]),
    (
        "NewOrder",
        &[
            ("orderId", "uint32"),
            ("instrument", "uint16"),
            ("side", "uint8"),
            ("quantity", "uint32"),
            ("price", "uint64"),
        ],
    ),
    ("Cancel", &[("orderId", "uint32")]),
    ("Heartbeat", &[]),
];

#[derive(Clone, Debug)]
pub struct Profile {
    pub id: u16,
    pub version: u16,
    pub header_bytes: usize,
    pub templates: Vec<Template>,
    pub policy: Policy,
}

#[derive(Clone, Debug)]
pub struct Template {
    pub name: String,
    pub id: u16,
    pub block_length: u16,
    pub frame_bytes: usize,
    // Full-frame byte offset and encoded width.
    pub fields: BTreeMap<String, (usize, usize)>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub allowed_instruments: Vec<u16>,
    pub max_quantity: u32,
    pub min_price: u64,
    pub max_price: u64,
    pub max_notional: u64,
    pub max_orders_per_window: u16,
    pub order_id_capacity: u16,
}

#[derive(Debug)]
struct Schema {
    id: u16,
    version: u16,
    header_bytes: usize,
    templates: Vec<Template>,
}

#[cfg(test)]
pub fn load(schema: &Path, policy: &Path) -> Result<Profile> {
    let schema_raw = read_input(schema)?;
    let policy_raw = read_input(policy)?;
    parse(&schema_raw, &policy_raw)
}

pub fn generate(schema: &Path, policy: &Path, out: &Path, check: bool) -> Result<Profile> {
    let schema_raw = read_input(schema)?;
    let policy_raw = read_input(policy)?;
    let profile = parse(&schema_raw, &policy_raw)?;
    let (cpp, sv) = emit::headers(&profile);
    let examples = json_text(&crate::examples::build(&profile))?;
    let hash = |bytes: &[u8]| hex::encode(Sha256::digest(bytes));
    let manifest = json_text(&json!({
        "schema_sha256": hash(&schema_raw),
        "policy_sha256": hash(&policy_raw),
        "schema_id": profile.id,
        "schema_version": profile.version,
        "artifacts": {
            "profile.hpp": hash(cpp.as_bytes()),
            "profile.svh": hash(sv.as_bytes()),
            "examples.json": hash(examples.as_bytes()),
        },
    }))?;

    if !check {
        fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    }
    for (name, content) in [
        ("profile.hpp", cpp),
        ("profile.svh", sv),
        ("examples.json", examples),
        ("manifest.json", manifest),
    ] {
        let destination = out.join(name);
        if check {
            let stale = || format!("missing or stale generated file: {}", destination.display());
            ensure!(destination.is_file(), "{}", stale());
            let existing = fs::read(&destination).with_context(stale)?;
            ensure!(existing == content.as_bytes(), "{}", stale());
        } else {
            fs::write(&destination, content)
                .with_context(|| format!("writing {}", destination.display()))?;
        }
    }
    Ok(profile)
}

fn read_input(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("reading {}", path.display()))
}

fn json_text(document: &Value) -> Result<String> {
    let mut text = serde_json::to_string_pretty(document)?;
    text.push('\n');
    Ok(text)
}

fn parse(schema_raw: &[u8], policy_raw: &[u8]) -> Result<Profile> {
    let Schema {
        id,
        version,
        header_bytes,
        templates,
    } = read_schema(schema_raw)?;
    Ok(Profile {
        id,
        version,
        header_bytes,
        templates,
        policy: read_policy(policy_raw)?,
    })
}

fn check_node(
    node: Node<'_, '_>,
    namespace: Option<&str>,
    tag: &str,
    attributes: &[&str],
    leaf: bool,
) -> Result<()> {
    let actual = node.tag_name();
    ensure!(
        actual.namespace() == namespace && actual.name() == tag,
        "expected {tag}, found {}",
        actual.name()
    );
    ensure!(
        node.attributes().len() == attributes.len()
            && node
                .attributes()
                .all(|attr| attr.namespace().is_none() && attributes.contains(&attr.name())),
        "unsupported or missing attributes on {tag}"
    );
    ensure!(
        node.children()
            .all(|child| !child.is_text() || child.text().unwrap_or_default().trim().is_empty()),
        "unexpected text in {tag}"
    );
    ensure!(
        !leaf || !node.children().any(|child| child.is_element()),
        "unexpected child element in {tag}"
    );
    Ok(())
}

fn read_xml_uint(value: &str, name: &str) -> Result<u16> {
    ensure!(
        !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()),
        "invalid unsigned integer for {name}"
    );
    let number = value
        .parse::<u16>()
        .with_context(|| format!("{name} must be within 1..65535"))?;
    ensure!(number > 0, "{name} must be within 1..65535");
    Ok(number)
}

fn read_schema(raw: &[u8]) -> Result<Schema> {
    let xml = std::str::from_utf8(raw).context("schema must use UTF-8")?;
    let xml = xml.strip_prefix('\u{feff}').unwrap_or(xml);
    ensure!(
        !xml.contains("<!DOCTYPE") && !xml.contains("<!ENTITY"),
        "DTD and entities are unsupported"
    );
    let document = Document::parse(xml)?;
    let root = document.root_element();
    check_node(
        root,
        Some(SBE_NS),
        "messageSchema",
        &["package", "id", "version", "byteOrder", "headerType"],
        false,
    )?;
    ensure!(
        root.attribute("byteOrder") == Some("littleEndian"),
        "SBE payload must use littleEndian"
    );
    ensure!(
        root.attribute("headerType") == Some("messageHeader"),
        "unexpected SBE header type"
    );
    ensure!(
        root.children().filter(|node| node.is_element()).count() == TEMPLATES.len() + 1,
        "expected one types section and four templates"
    );
    let id = read_xml_uint(root.attribute("id").unwrap(), "schema ID")?;
    let version = read_xml_uint(root.attribute("version").unwrap(), "schema version")?;
    let mut children = root.children().filter(|node| node.is_element());
    let (widths, header_bytes) = read_types(children.next().unwrap())?;

    let mut template_ids = BTreeSet::new();
    let mut template_names = BTreeSet::new();
    let mut templates = Vec::with_capacity(TEMPLATES.len());
    for message in children {
        let template = read_template(message, &widths, header_bytes)?;
        ensure!(
            template_names.insert(template.name.clone()),
            "unexpected template {}",
            template.name
        );
        ensure!(
            template_ids.insert(template.id),
            "duplicate template ID {}",
            template.id
        );
        templates.push(template);
    }
    Ok(Schema {
        id,
        version,
        header_bytes,
        templates,
    })
}

fn read_types(types: Node<'_, '_>) -> Result<(BTreeMap<&'static str, usize>, usize)> {
    check_node(types, None, "types", &[], false)?;
    let mut widths = BTreeMap::new();
    let mut header = None;
    for node in types.children().filter(|node| node.is_element()) {
        if node.has_tag_name("composite") {
            check_node(node, None, "composite", &["name"], false)?;
            ensure!(
                header.is_none() && node.attribute("name") == Some("messageHeader"),
                "only the messageHeader composite is supported"
            );
            header = Some(node);
            continue;
        }

        let name = node.attribute("name").unwrap_or_default();
        let (name, width) = if name == "hmacSha256" {
            check_node(
                node,
                None,
                "type",
                &["name", "primitiveType", "length"],
                true,
            )?;
            ensure!(
                node.attribute("primitiveType") == Some("uint8")
                    && node.attribute("length") == Some("32"),
                "hmacSha256 must contain exactly 32 uint8 values"
            );
            ("hmacSha256", 32)
        } else {
            check_node(node, None, "type", &["name", "primitiveType"], true)?;
            PRIMITIVES
                .into_iter()
                .find(|(primitive, _)| {
                    *primitive == name && node.attribute("primitiveType") == Some(name)
                })
                .with_context(|| format!("unsupported type {name}"))?
        };
        ensure!(
            widths.insert(name, width).is_none(),
            "duplicate type {name}"
        );
    }
    ensure!(
        widths.len() == PRIMITIVES.len() + 1,
        "missing required encoding"
    );
    let header = header.context("invalid message header layout")?;
    let fields = || header.children().filter(|node| node.is_element());
    ensure!(
        fields().count() == HEADER.len(),
        "invalid message header layout"
    );
    for (node, name) in fields().zip(HEADER) {
        check_node(node, None, "type", &["name", "primitiveType"], true)?;
        ensure!(
            node.attribute("name") == Some(name)
                && node.attribute("primitiveType") == Some("uint16"),
            "invalid {name} header field"
        );
    }
    let header_bytes = HEADER.len() * widths["uint16"];
    Ok((widths, header_bytes))
}

fn read_template(
    message: Node<'_, '_>,
    widths: &BTreeMap<&str, usize>,
    header_bytes: usize,
) -> Result<Template> {
    check_node(
        message,
        Some(SBE_NS),
        "message",
        &["name", "id", "blockLength"],
        false,
    )?;
    let name = message.attribute("name").unwrap();
    let (_, template_fields) = TEMPLATES
        .into_iter()
        .find(|(template_name, _)| *template_name == name)
        .with_context(|| format!("unexpected template {name}"))?;
    let id = read_xml_uint(message.attribute("id").unwrap(), "template ID")?;
    let block_length = read_xml_uint(message.attribute("blockLength").unwrap(), "block length")?;
    let children = || message.children().filter(|node| node.is_element());
    ensure!(
        children().count() == COMMON_FIELDS.len() + template_fields.len(),
        "unexpected field count in {name}"
    );
    let mut offset = SOFH_BYTES + header_bytes;
    let mut fields = BTreeMap::new();
    let mut field_ids = BTreeSet::new();
    let expected_fields = COMMON_FIELDS
        .into_iter()
        .chain(template_fields.iter().copied());
    for (field, (field_name, field_type)) in children().zip(expected_fields) {
        check_node(field, None, "field", &["name", "id", "type"], true)?;
        ensure!(
            field.attribute("name") == Some(field_name)
                && field.attribute("type") == Some(field_type),
            "expected {name}.{field_name} of type {field_type}"
        );
        let field_id = read_xml_uint(field.attribute("id").unwrap(), "field ID")?;
        ensure!(
            field_ids.insert(field_id),
            "duplicate field ID {field_id} in {name}"
        );
        let width = widths[field_type];
        fields.insert(field_name.to_owned(), (offset, width));
        offset += width;
    }
    ensure!(
        offset == SOFH_BYTES + header_bytes + usize::from(block_length)
            && offset <= MAX_FRAME_BYTES,
        "block length for {name} must exactly match its fixed fields and fit the receive buffer"
    );
    Ok(Template {
        name: name.to_owned(),
        id,
        block_length,
        frame_bytes: offset,
        fields,
    })
}

fn read_policy(raw: &[u8]) -> Result<Policy> {
    let json = decode_policy(raw).context("invalid policy encoding")?;
    ensure!(
        json.trim_start_matches([' ', '\t', '\n', '\r'])
            .starts_with('{'),
        "unexpected or missing policy keys"
    );
    // The struct deserializer rejects duplicate fields and unknown keys.
    let policy: Policy = serde_json::from_str(&json).context("invalid policy JSON")?;
    for (name, value, max) in [
        (
            "max_quantity",
            u64::from(policy.max_quantity),
            u64::from(u32::MAX),
        ),
        ("min_price", policy.min_price, u64::MAX),
        ("max_price", policy.max_price, u64::MAX),
        ("max_notional", policy.max_notional, u64::MAX),
        (
            "max_orders_per_window",
            u64::from(policy.max_orders_per_window),
            u64::from(u16::MAX),
        ),
        (
            "order_id_capacity",
            u64::from(policy.order_id_capacity),
            u64::from(u16::MAX),
        ),
    ] {
        ensure!(value > 0, "{name} must be an integer within 1..{max}");
    }
    ensure!(
        policy.min_price <= policy.max_price,
        "min_price exceeds max_price"
    );
    ensure!(
        !policy.allowed_instruments.is_empty(),
        "allowed_instruments must be a nonempty list"
    );
    let mut seen = BTreeSet::new();
    for &instrument in &policy.allowed_instruments {
        ensure!(
            instrument > 0,
            "instrument IDs must be integers within 1..65535"
        );
        ensure!(seen.insert(instrument), "duplicate allowed instrument ID");
    }
    Ok(policy)
}

// JSON input can use UTF-8, UTF-16, or UTF-32. A valid policy starts with an
// ASCII object delimiter or JSON whitespace, which also identifies BOM-less inputs.
fn decode_policy(raw: &[u8]) -> Result<Cow<'_, str>> {
    match raw {
        [0xff, 0xfe, 0, 0, data @ ..] => decode_utf32(data, u32::from_le_bytes),
        [0, 0, 0xfe, 0xff, data @ ..] => decode_utf32(data, u32::from_be_bytes),
        [0xff, 0xfe, data @ ..] => decode_utf16(data, u16::from_le_bytes),
        [0xfe, 0xff, data @ ..] => decode_utf16(data, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, data @ ..] => Ok(Cow::Borrowed(std::str::from_utf8(data)?)),
        [0, 0, 0, _, ..] => decode_utf32(raw, u32::from_be_bytes),
        [_, 0, 0, 0, ..] => decode_utf32(raw, u32::from_le_bytes),
        [0, _, ..] => decode_utf16(raw, u16::from_be_bytes),
        [_, 0, ..] => decode_utf16(raw, u16::from_le_bytes),
        _ => Ok(Cow::Borrowed(std::str::from_utf8(raw)?)),
    }
}

fn decode_utf16(data: &[u8], read: fn([u8; 2]) -> u16) -> Result<Cow<'_, str>> {
    let chunks = data.chunks_exact(2);
    ensure!(chunks.remainder().is_empty(), "incomplete UTF-16 code unit");
    let units = chunks.map(|chunk| read([chunk[0], chunk[1]]));
    let string = char::decode_utf16(units).collect::<std::result::Result<String, _>>()?;
    Ok(Cow::Owned(string))
}

fn decode_utf32(data: &[u8], read: fn([u8; 4]) -> u32) -> Result<Cow<'_, str>> {
    let chunks = data.chunks_exact(4);
    ensure!(chunks.remainder().is_empty(), "incomplete UTF-32 code unit");
    let string = chunks
        .map(|chunk| char::from_u32(read([chunk[0], chunk[1], chunk[2], chunk[3]])))
        .collect::<Option<String>>()
        .context("invalid UTF-32 code point")?;
    Ok(Cow::Owned(string))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = include_str!("../schema/order-entry.xml");
    const POLICY: &str = include_str!("../policy/default.json");

    #[test]
    fn schema_reads_configurable_ids_and_preserves_wire_layout() -> Result<()> {
        let schema = SCHEMA
            .replace("id=\"1\" version=\"1\"", "id=\"42\" version=\"9\"")
            .replace("name=\"NewOrder\" id=\"2\"", "name=\"NewOrder\" id=\"71\"");
        let profile = parse(schema.as_bytes(), POLICY.as_bytes())?;
        assert_eq!(
            (profile.id, profile.version, profile.header_bytes),
            (42, 9, 8)
        );
        assert_eq!(profile.templates[0].fields["mac"], (22, 32));
        let order = &profile.templates[1];
        assert_eq!(order.name, "NewOrder");
        assert_eq!(
            (order.id, order.block_length, order.frame_bytes),
            (71, 27, 41)
        );
        assert_eq!(order.fields["price"], (33, 8));
        Ok(())
    }

    #[test]
    fn schema_rejects_unsupported_encodings_and_invalid_layouts() {
        for (from, to, reason) in [
            ("<types>", "<types>unexpected", "unexpected text"),
            ("littleEndian", "bigEndian", "must use littleEndian"),
            (
                "package=\"sim.orderentry\"",
                "package=\"sim.orderentry\" extra=\"1\"",
                "unsupported or missing attributes",
            ),
            (
                "length=\"32\"",
                "length=\"31\"",
                "hmacSha256 must contain exactly 32",
            ),
            (
                "name=\"Setup\" id=\"1\"",
                "name=\"Setup\" id=\"2\"",
                "duplicate template ID",
            ),
            (
                "name=\"Setup\" id=\"1\"",
                "name=\"Setup\" id=\"0\"",
                "template ID must be within",
            ),
            (
                "blockLength=\"40\"",
                "blockLength=\"41\"",
                "block length for Setup",
            ),
            (
                "name=\"mac\" id=\"3\"",
                "name=\"mac\" id=\"2\"",
                "duplicate field ID",
            ),
            (
                "name=\"price\" id=\"8\" type=\"uint64\"",
                "name=\"price\" id=\"8\" type=\"uint32\"",
                "expected NewOrder.price of type uint64",
            ),
            (
                "primitiveType=\"uint16\"/>",
                "primitiveType=\"uint16\"><extra/></type>",
                "unexpected child element",
            ),
            (
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
                "<!DOCTYPE messageSchema>",
                "DTD and entities are unsupported",
            ),
        ] {
            let invalid = SCHEMA.replacen(from, to, 1);
            assert_ne!(invalid, SCHEMA);
            let error = read_schema(invalid.as_bytes()).unwrap_err();
            assert!(format!("{error:#}").contains(reason), "{error:#}");
        }
    }

    #[test]
    fn policy_rejects_noncanonical_keys_and_invalid_values() {
        for (from, to, reason) in [
            (
                "\"max_quantity\": 1000",
                "\"max_quantity\": 1000, \"max_quantity\": 1000",
                "duplicate field",
            ),
            (
                "\"max_quantity\": 1000",
                "\"extra_quantity\": 1000",
                "unknown field",
            ),
            ("\"max_quantity\": 1000,", "", "missing field"),
            ("1000,", "1000.0,", "invalid type"),
            ("1000,", "true,", "invalid type"),
            ("1000,", "4294967296,", "invalid value"),
            ("1000,", "0,", "max_quantity must be an integer within"),
            (
                "\"min_price\": 10",
                "\"min_price\": 100001",
                "min_price exceeds max_price",
            ),
            ("[1, 2]", "[]", "must be a nonempty list"),
            ("[1, 2]", "[1, 0]", "instrument IDs must be integers within"),
            ("[1, 2]", "[1, 1]", "duplicate allowed instrument ID"),
        ] {
            let invalid = POLICY.replacen(from, to, 1);
            assert_ne!(invalid, POLICY);
            let error = read_policy(invalid.as_bytes()).unwrap_err();
            assert!(format!("{error:#}").contains(reason), "{error:#}");
        }
        assert!(read_policy(b"[[1,2],1000,10,100000,10000000,4,16]").is_err());
    }

    #[test]
    fn policy_accepts_unsigned_limits_and_unicode_encodings() -> Result<()> {
        let large = POLICY.replace("10000000", "18446744073709551615");
        let bytes = large.as_bytes();
        let utf8_bom = [b"\xef\xbb\xbf".as_slice(), bytes].concat();
        let utf16_le: Vec<_> = large.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let utf16_be: Vec<_> = large.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let utf32_le: Vec<_> = large
            .chars()
            .flat_map(|ch| u32::from(ch).to_le_bytes())
            .collect();
        let utf32_be: Vec<_> = large
            .chars()
            .flat_map(|ch| u32::from(ch).to_be_bytes())
            .collect();
        for input in [&utf8_bom, &utf16_le, &utf16_be, &utf32_le, &utf32_be] {
            assert_eq!(read_policy(input)?.max_notional, u64::MAX);
        }
        Ok(())
    }

    #[test]
    fn generation_check_does_not_create_or_repair_outputs() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let schema = root.join("schema/order-entry.xml");
        let policy = root.join("policy/default.json");
        let temp = tempfile::tempdir()?;
        let out = temp.path().join("generated");
        assert!(generate(&schema, &policy, &out, true).is_err());
        assert!(!out.exists());
        generate(&schema, &policy, &out, false)?;
        generate(&schema, &policy, &out, true)?;
        let stale = out.join("profile.hpp");
        fs::write(&stale, b"stale")?;
        let error = generate(&schema, &policy, &out, true).unwrap_err();
        assert!(error
            .to_string()
            .contains("missing or stale generated file"));
        assert_eq!(fs::read(stale)?, b"stale");
        Ok(())
    }
}
