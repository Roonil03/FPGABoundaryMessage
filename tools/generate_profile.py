#!/usr/bin/env python3
"""Validate the simulator SBE subset and emit the shared frame and policy contract."""

import argparse
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re
import sys
from xml.etree import ElementTree as ET

from profile_examples import build_examples


ROOT = Path(__file__).resolve().parents[1]
SBE = "{http://fixprotocol.io/2016/sbe}"
SOFH_BYTES = 6
MAX_FRAME_BYTES = 64
ENCODING_TYPE = 0xEB50
TEST_KEY = b"fpga-sim-test-key"
REASONS = (
    "OK", "FRAME_LENGTH", "ENCODING", "SCHEMA", "TEMPLATE", "BLOCK_LENGTH",
    "AUTH", "EPOCH", "UNARMED", "DUPLICATE_SEQ", "STALE_SEQ", "GAP",
    "SEQ_EXHAUSTED", "KILLED", "FIELD", "DUPLICATE_ID", "UNKNOWN_ID",
    "INSTRUMENT", "QUANTITY", "PRICE", "OVERFLOW", "NOTIONAL", "RATE",
    "CAPACITY", "SETUP_SEQ", "SETUP_ACCEPTED", "RECOVERED",
)
CPP_REASON_NAMES = {"TEMPLATE": "template_"}
PRIMITIVES = {"uint8": 1, "uint16": 2, "uint32": 4, "uint64": 8}
HEADER = ("blockLength", "templateId", "schemaId", "version")
COMMON_FIELDS = (("epoch", "uint32"), ("sequence", "uint32"))
TEMPLATES = {
    "Setup": (("mac", "hmacSha256"),),
    "NewOrder": (
        ("orderId", "uint32"), ("instrument", "uint16"), ("side", "uint8"),
        ("quantity", "uint32"), ("price", "uint64"),
    ),
    "Cancel": (("orderId", "uint32"),),
    "Heartbeat": (),
}
POLICY_WIDTHS = {
    "max_quantity": 32,
    "min_price": 64,
    "max_price": 64,
    "max_notional": 64,
    "max_orders_per_window": 16,
    "order_id_capacity": 16,
}


@dataclass(frozen=True)
class Template:
    name: str
    id: int
    block_length: int
    frame_bytes: int
    fields: dict[str, tuple[int, int]]  # Full-frame byte offset and encoded width.


@dataclass(frozen=True)
class Schema:
    id: int
    version: int
    header_bytes: int
    templates: tuple[Template, ...]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_node(node, tag, attributes=(), *, leaf=False):
    require(node.tag == tag, f"expected {tag}, found {node.tag}")
    require(set(node.attrib) == set(attributes),
            f"unsupported or missing attributes on {tag}: {sorted(node.attrib)}")
    require(not ((node.text or "").strip() or (node.tail or "").strip()),
            f"unexpected text in {tag}")
    require(not (leaf and len(node)), f"unexpected child element in {tag}")


def read_xml_uint(value, name, bits):
    require(re.fullmatch(r"[0-9]+", value), f"invalid unsigned integer for {name}")
    number = int(value)
    require(0 < number < 1 << bits, f"{name} must be within 1..{(1 << bits) - 1}")
    return number


def read_schema(raw):
    xml = raw.decode("utf-8-sig")
    require("<!DOCTYPE" not in xml and "<!ENTITY" not in xml, "DTD and entities are unsupported")
    root = ET.fromstring(xml)
    check_node(root, SBE + "messageSchema", ("package", "id", "version", "byteOrder", "headerType"))
    require(root.get("byteOrder") == "littleEndian", "SBE payload must use littleEndian")
    require(root.get("headerType") == "messageHeader", "unexpected SBE header type")
    require(len(root) == len(TEMPLATES) + 1, "expected one types section and four templates")
    schema_id = read_xml_uint(root.get("id"), "schema ID", 16)
    version = read_xml_uint(root.get("version"), "schema version", 16)

    types = root[0]
    check_node(types, "types")
    widths = {}
    header = None
    for node in types:
        if node.tag == "composite":
            check_node(node, "composite", ("name",))
            require(header is None and node.get("name") == "messageHeader",
                    "only the messageHeader composite is supported")
            header = node
        else:
            name = node.get("name")
            array = name == "hmacSha256"
            attributes = ("name", "primitiveType", "length") if array else ("name", "primitiveType")
            check_node(node, "type", attributes, leaf=True)
            require(name not in widths, f"duplicate type {name}")
            if array:
                require(node.get("primitiveType") == "uint8" and node.get("length") == "32",
                        "hmacSha256 must contain exactly 32 uint8 values")
                widths[name] = 32
            else:
                require(name in PRIMITIVES and node.get("primitiveType") == name,
                        f"unsupported type {name}")
                widths[name] = PRIMITIVES[name]
    require(set(widths) == set(PRIMITIVES) | {"hmacSha256"}, "missing required encoding")
    require(header is not None and len(header) == len(HEADER), "invalid message header layout")
    for node, name in zip(header, HEADER):
        check_node(node, "type", ("name", "primitiveType"), leaf=True)
        require(node.get("name") == name and node.get("primitiveType") == "uint16",
                f"invalid {name} header field")
    header_bytes = len(HEADER) * widths["uint16"]

    templates = []
    template_ids = set()
    template_names = set()
    for message in list(root)[1:]:
        check_node(message, SBE + "message", ("name", "id", "blockLength"))
        name = message.get("name")
        require(name in TEMPLATES and name not in template_names, f"unexpected template {name}")
        template_names.add(name)
        template_id = read_xml_uint(message.get("id"), "template ID", 16)
        require(template_id not in template_ids, f"duplicate template ID {template_id}")
        template_ids.add(template_id)
        block = read_xml_uint(message.get("blockLength"), "block length", 16)
        expected_fields = COMMON_FIELDS + TEMPLATES[name]
        require(len(message) == len(expected_fields), f"unexpected field count in {name}")
        offset = SOFH_BYTES + header_bytes
        fields = {}
        field_ids = set()
        for field, (field_name, field_type) in zip(message, expected_fields):
            check_node(field, "field", ("name", "id", "type"), leaf=True)
            require(field.get("name") == field_name and field.get("type") == field_type,
                    f"expected {name}.{field_name} of type {field_type}")
            field_id = read_xml_uint(field.get("id"), "field ID", 16)
            require(field_id not in field_ids, f"duplicate field ID {field_id} in {name}")
            field_ids.add(field_id)
            width = widths[field_type]
            fields[field_name] = (offset, width)
            offset += width
        require(offset == SOFH_BYTES + header_bytes + block and offset <= MAX_FRAME_BYTES,
                f"block length for {name} must exactly match its fixed fields and fit the receive buffer")
        templates.append(Template(name, template_id, block, offset, fields))
    return Schema(schema_id, version, header_bytes, tuple(templates))


def unique_keys(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate policy key {key}")
        result[key] = value
    return result


def read_policy(raw):
    policy = json.loads(raw, object_pairs_hook=unique_keys)
    require(isinstance(policy, dict) and set(policy) == set(POLICY_WIDTHS) | {"allowed_instruments"},
            "unexpected or missing policy keys")
    for key, bits in POLICY_WIDTHS.items():
        value = policy[key]
        require(type(value) is int and 0 < value < 1 << bits,
                f"{key} must be an integer within 1..{(1 << bits) - 1}")
    require(policy["min_price"] <= policy["max_price"], "min_price exceeds max_price")
    instruments = policy["allowed_instruments"]
    require(isinstance(instruments, list) and instruments, "allowed_instruments must be a nonempty list")
    require(all(type(value) is int and 0 < value < 1 << 16 for value in instruments),
            "instrument IDs must be integers within 1..65535")
    require(len(instruments) == len(set(instruments)), "duplicate allowed instrument ID")
    return policy


def snake_case(name):
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def constants(schema, policy):
    # A width of zero denotes a small index or size for use in byte-buffer expressions.
    size_constants = {
        "sofh_bytes": SOFH_BYTES,
        "sbe_header_bytes": schema.header_bytes,
        "max_frame_bytes": MAX_FRAME_BYTES,
        "min_frame_bytes": SOFH_BYTES + schema.header_bytes,
        "message_length_offset": 0,
        "encoding_type_offset": 4,
        "epoch_offset": SOFH_BYTES + schema.header_bytes,
        "sequence_offset": SOFH_BYTES + schema.header_bytes + PRIMITIVES["uint32"],
    }
    size_constants.update({f"{snake_case(name)}_offset": SOFH_BYTES + index * PRIMITIVES["uint16"]
                           for index, name in enumerate(HEADER)})
    values = {name: (value, 0) for name, value in size_constants.items()}
    values.update({"encoding_type": (ENCODING_TYPE, 16), "schema_id": (schema.id, 16),
                   "schema_version": (schema.version, 16), "side_buy": (1, 8), "side_sell": (2, 8)})
    for template in schema.templates:
        name = snake_case(template.name)
        values[f"{name}_template_id"] = (template.id, 16)
        values[f"{name}_block_length"] = (template.block_length, 16)
        values[f"{name}_frame_bytes"] = (template.frame_bytes, 0)
        for field, (offset, width) in template.fields.items():
            field_name = f"{name}_{snake_case(field)}"
            values[f"{field_name}_offset"] = (offset, 0)
            values[f"{field_name}_bytes"] = (width, 0)
    values.update({name: (policy[name], width) for name, width in POLICY_WIDTHS.items()})
    return values


def format_cpp(schema, policy, values):
    lines = ["// Generated by tools/generate_profile.py.", "#pragma once", "",
             "#include <array>", "#include <cstddef>", "#include <cstdint>",
             "#include <string_view>", "", "namespace profile {", ""]
    for name, (value, bits) in values.items():
        value_type = f"std::uint{bits}_t" if bits else "std::size_t"
        literal = f"{value}ULL" if bits == 64 else str(value)
        lines.append(f"inline constexpr {value_type} {name} = {literal};")
    lines += ["", "enum class Reason : std::uint8_t {"]
    lines.extend(f"    {CPP_REASON_NAMES.get(name, name.lower())} = {value},"
                 for value, name in enumerate(REASONS))
    lines += ["};", "", "constexpr std::string_view reason_name(Reason reason) {", "    switch (reason) {"]
    lines.extend(f'        case Reason::{CPP_REASON_NAMES.get(name, name.lower())}: return "{name}";'
                 for name in REASONS)
    lines += ["    }", '    return "UNKNOWN_REASON";', "}", "", "struct TemplateInfo {",
              "    std::uint16_t id;", "    std::uint16_t block_length;", "    std::size_t frame_bytes;",
              "};", "", f"inline constexpr std::array<TemplateInfo, {len(schema.templates)}> templates{{{{"]
    for template in schema.templates:
        name = snake_case(template.name)
        lines.append(f"    {{{name}_template_id, {name}_block_length, {name}_frame_bytes}},")
    lines += ["}};", ""]
    instruments = ", ".join(map(str, policy["allowed_instruments"]))
    lines.append(f"inline constexpr std::array<std::uint16_t, {len(policy['allowed_instruments'])}> "
                 f"allowed_instruments{{{instruments}}};")
    key = ", ".join(f"0x{byte:02x}" for byte in TEST_KEY)
    lines += [f"inline constexpr std::array<std::uint8_t, {len(TEST_KEY)}> test_key{{{key}}};",
              "", "}  // namespace profile", ""]
    return "\n".join(lines)


def format_sv(policy, values):
    lines = ["// Generated by tools/generate_profile.py. Include inside the gate module."]
    for name, (value, bits) in values.items():
        # Capacity and rate limits size bounded RTL state and its sizing expressions.
        if bits and name not in ("order_id_capacity", "max_orders_per_window"):
            lines.append(f"localparam logic [{bits - 1}:0] {name.upper()} = {bits}'d{value};")
        else:
            lines.append(f"localparam int {name.upper()} = {value};")
    lines.append("")
    lines.extend(f"localparam logic [7:0] REASON_{name} = 8'd{value};"
                 for value, name in enumerate(REASONS))
    lines += ["", "function automatic logic allowed_instrument(input logic [15:0] instrument);",
              "    case (instrument)"]
    permitted = ", ".join(f"16'd{value}" for value in policy["allowed_instruments"])
    lines += [f"        {permitted}: allowed_instrument = 1'b1;",
              "        default: allowed_instrument = 1'b0;", "    endcase", "endfunction", ""]
    return "\n".join(lines)


def json_text(document):
    return json.dumps(document, indent=2) + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--schema", type=Path, default=ROOT / "schema/order-entry.xml")
    parser.add_argument("--policy", type=Path, default=ROOT / "policy/default.json")
    parser.add_argument("--out-dir", type=Path, default=ROOT / "generated")
    parser.add_argument("--check", action="store_true", help="check existing files without writing")
    args = parser.parse_args(argv)

    try:
        schema_raw = args.schema.read_bytes()
        policy_raw = args.policy.read_bytes()
        schema = read_schema(schema_raw)
        policy = read_policy(policy_raw)
        values = constants(schema, policy)
        outputs = {
            "profile.hpp": format_cpp(schema, policy, values),
            "profile.svh": format_sv(policy, values),
            "examples.json": json_text(build_examples(schema, policy, TEST_KEY, ENCODING_TYPE)),
        }
        outputs["manifest.json"] = json_text({
            "schema_sha256": hashlib.sha256(schema_raw).hexdigest(),
            "policy_sha256": hashlib.sha256(policy_raw).hexdigest(),
            "schema_id": schema.id,
            "schema_version": schema.version,
            "artifacts": {name: hashlib.sha256(content.encode("utf-8")).hexdigest()
                          for name, content in outputs.items()},
        })
        if not args.check:
            args.out_dir.mkdir(parents=True, exist_ok=True)
        for name, content in outputs.items():
            destination = args.out_dir / name
            expected = content.encode("utf-8")
            if args.check:
                require(destination.is_file() and destination.read_bytes() == expected,
                        f"missing or stale generated file: {destination}")
            else:
                destination.write_bytes(expected)
    except (OSError, ValueError, ET.ParseError) as error:
        parser.exit(1, f"profile generation failed: {error}\n")


if __name__ == "__main__":
    sys.exit(main())
