//! Port of `engine/message.h`: `CMsgPacker`.

use std::ops::{Deref, DerefMut};

use renet_shared::packer::Packer;

use crate::NetMessage;

/// `CMsgPacker`: a [`Packer`] tagged with the message id and routing flags.
#[derive(Clone, Debug)]
pub struct MsgPacker {
    pub packer: Packer,
    pub msg_id: i32,
    pub system: bool,
    pub no_translate: bool,
}

impl MsgPacker {
    pub fn new(msg_id: i32, system: bool, no_translate: bool) -> Self {
        MsgPacker {
            packer: Packer::new(),
            msg_id,
            system,
            no_translate,
        }
    }

    /// `CMsgPacker(const T *, ...)`: uses `T::ms_MsgId`.
    pub fn for_msg<T: NetMessage>(system: bool, no_translate: bool) -> Self {
        Self::new(T::MSG_ID, system, no_translate)
    }
}

impl Deref for MsgPacker {
    type Target = Packer;

    fn deref(&self) -> &Packer {
        &self.packer
    }
}

impl DerefMut for MsgPacker {
    fn deref_mut(&mut self) -> &mut Packer {
        &mut self.packer
    }
}
