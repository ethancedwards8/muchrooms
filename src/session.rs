// Copyright (C) 2022-2099 The crate authors.
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU Affero General Public License as published by the
// Free Software Foundation, either version 3 of the License, or (at your
// option) any later version.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero General Public License
// for more details.
//
// You should have received a copy of the GNU Affero General Public License
// along with this program. If not, see <https://www.gnu.org/licenses/>.

use crate::error::Error;
use crate::presence::PresenceFull;

use xmpp_parsers::{presence::Presence, FullJid, Jid};

pub type Nick = String;

/// An occupant session
#[derive(Debug, Clone)]
pub struct Session {
    pub presence: PresenceFull,
}

impl Session {
    /// Ensure presence doesn't contain payloads that would impersonate us
    fn filter_presence(presence: PresenceFull) -> PresenceFull {
        presence
    }

    pub fn real(&self) -> &FullJid {
        match &self.presence.from {
            Some(Jid::Full(full)) => full,
            _ => unreachable!(),
        }
    }

    pub fn participant(&self) -> &FullJid {
        match &self.presence.to {
            Some(Jid::Full(full)) => full,
            _ => unreachable!(),
        }
    }
}

impl PartialEq for Session {
    fn eq(&self, other: &Session) -> bool {
        self.real() == other.real() // && self.participant() == other.participant()
    }
}

impl TryFrom<PresenceFull> for Session {
    type Error = Error;

    fn try_from(presence: PresenceFull) -> Result<Session, Error> {
        let presence = Session::filter_presence(presence);
        Ok(Session { presence })
    }
}

impl TryFrom<Presence> for Session {
    type Error = Error;

    fn try_from(presence: Presence) -> Result<Session, Error> {
        let presence: PresenceFull = PresenceFull::try_from(presence)?;
        Ok(Session {
            presence: Session::filter_presence(presence),
        })
    }
}
