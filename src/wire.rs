use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::profile::{Profile, Template, ENCODING_TYPE, KEY, SOFH_BYTES};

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
            cancel: template("Cancel"),
            new_order: template("NewOrder"),
        }
    }

    pub fn setup(&self, epoch: u32) -> Vec<u8> {
        let mut frame = self.packet(self.setup, epoch, 0);
        let (offset, _) = self.setup.fields["mac"];
        let mut mac = Hmac::<Sha256>::new_from_slice(KEY).expect("HMAC accepts any key length");
        mac.update(&frame[..offset]);
        frame[offset..].copy_from_slice(&mac.finalize().into_bytes());
        frame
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
