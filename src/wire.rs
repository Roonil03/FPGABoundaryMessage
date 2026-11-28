use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::profile::{Profile, Template, ENCODING_TYPE, KEY, SOFH_BYTES};

const TEMPLATE_ID_OFFSET: usize = SOFH_BYTES + 2;

#[derive(Clone, Copy)]
pub struct Order {
    pub order_id: u32,
    pub instrument: u16,
    pub side: u8,
    pub quantity: u32,
    pub price: u64,
}

pub struct Wire<'a> {
    profile: &'a Profile,
    setup: &'a Template,
    heartbeat: &'a Template,
    cancel: &'a Template,
    new_order: &'a Template,
}

impl<'a> Wire<'a> {
    pub fn new(profile: &'a Profile) -> Self {
        let template = |name| {
            profile
                .templates
                .iter()
                .find(|template| template.name == name)
                .expect("validated schema contains all required templates")
        };
        Self {
            profile,
            setup: template("Setup"),
            heartbeat: template("Heartbeat"),
            cancel: template("Cancel"),
            new_order: template("NewOrder"),
        }
    }

    pub fn setup(&self, epoch: u32) -> Vec<u8> {
        self.setup_with_sequence(epoch, 0)
    }

    pub(crate) fn setup_with_sequence(&self, epoch: u32, sequence: u32) -> Vec<u8> {
        let mut frame = self.packet(self.setup, epoch, sequence);
        let (offset, _) = self.setup.fields["mac"];
        let mut mac = Hmac::<Sha256>::new_from_slice(KEY).expect("HMAC accepts any key length");
        mac.update(&frame[..offset]);
        frame[offset..].copy_from_slice(&mac.finalize().into_bytes());
        frame
    }

    pub fn heartbeat(&self, epoch: u32, sequence: u32) -> Vec<u8> {
        self.packet(self.heartbeat, epoch, sequence)
    }

    pub fn cancel(&self, epoch: u32, sequence: u32, order_id: u32) -> Vec<u8> {
        let mut frame = self.packet(self.cancel, epoch, sequence);
        write_field(&mut frame, self.cancel, "orderId", &order_id.to_le_bytes());
        frame
    }

    pub fn default_order(&self, order_id: u32) -> Order {
        Order {
            order_id,
            instrument: self.profile.policy.allowed_instruments[0],
            side: 1,
            quantity: 1,
            price: self.profile.policy.min_price,
        }
    }

    pub fn order(&self, epoch: u32, sequence: u32, order: Order) -> Vec<u8> {
        let template = self.new_order;
        let mut frame = self.packet(template, epoch, sequence);
        write_field(
            &mut frame,
            template,
            "orderId",
            &order.order_id.to_le_bytes(),
        );
        write_field(
            &mut frame,
            template,
            "instrument",
            &order.instrument.to_le_bytes(),
        );
        write_field(&mut frame, template, "side", &[order.side]);
        write_field(
            &mut frame,
            template,
            "quantity",
            &order.quantity.to_le_bytes(),
        );
        write_field(&mut frame, template, "price", &order.price.to_le_bytes());
        frame
    }

    pub fn authentication(&self, frame: &[u8]) -> bool {
        if frame.len() != self.setup.frame_bytes
            || frame[TEMPLATE_ID_OFFSET..TEMPLATE_ID_OFFSET + 2] != self.setup.id.to_le_bytes()
        {
            return false;
        }

        let (offset, _) = self.setup.fields["mac"];
        let (message, tag) = frame.split_at(offset);
        let mut mac = Hmac::<Sha256>::new_from_slice(KEY).expect("HMAC accepts any key length");
        mac.update(message);
        mac.verify_slice(tag).is_ok()
    }

    fn packet(&self, template: &Template, epoch: u32, sequence: u32) -> Vec<u8> {
        let mut frame = vec![0; template.frame_bytes];
        frame[..4].copy_from_slice(&(template.frame_bytes as u32).to_be_bytes());
        frame[4..SOFH_BYTES].copy_from_slice(&ENCODING_TYPE.to_be_bytes());
        for (field, value) in frame[SOFH_BYTES..SOFH_BYTES + self.profile.header_bytes]
            .chunks_exact_mut(2)
            .zip([
                template.block_length,
                template.id,
                self.profile.id,
                self.profile.version,
            ])
        {
            field.copy_from_slice(&value.to_le_bytes());
        }
        write_field(&mut frame, template, "epoch", &epoch.to_le_bytes());
        write_field(&mut frame, template, "sequence", &sequence.to_le_bytes());
        frame
    }
}

fn write_field(frame: &mut [u8], template: &Template, name: &str, bytes: &[u8]) {
    let (offset, width) = template.fields[name];
    frame[offset..offset + width].copy_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::profile;

    #[test]
    fn packets_use_the_configured_schema_and_policy() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut profile = profile::load(
            &root.join("schema/order-entry.xml"),
            &root.join("policy/default.json"),
        )
        .unwrap();
        profile.id = 42;
        profile.version = 9;
        for (index, template) in profile.templates.iter_mut().enumerate() {
            template.id = 71 + index as u16;
        }
        profile.policy.allowed_instruments = vec![37];
        profile.policy.min_price = 500;

        let wire = Wire::new(&profile);
        let setup = wire.setup(6);
        assert_eq!(
            hex::encode(&setup),
            concat!(
                "00000036eb50280047002a0009000600000000000000",
                "bb68acebbb7574d018377dd04f4b66dd403fccc96c48cac3cb4360c36ff775d6"
            )
        );
        assert!(wire.authentication(&setup));
        assert!(!wire.authentication(&setup[..setup.len() - 1]));
        let mut changed = setup.clone();
        changed[22] ^= 1;
        assert!(!wire.authentication(&changed));
        changed = setup;
        changed[14] ^= 1;
        assert!(!wire.authentication(&changed));

        let order = wire.order(6, 1, wire.default_order(8));
        assert_eq!(
            hex::encode(order),
            "00000029eb501b0048002a00090006000000010000000800000025000101000000f401000000000000"
        );
    }
}
