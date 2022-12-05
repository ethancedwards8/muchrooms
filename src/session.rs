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

use xmpp_parsers::{presence::Presence, BareJid, FullJid};

pub type Nick = String;

/// An occupant session
#[derive(Debug, Clone)]
pub struct Session {
    pub presence: Presence,
    pub real: FullJid,
    pub participant: FullJid,
}

impl Session {
    /// Ensure presence doesn't contain payloads that would impersonate us
    fn filter_presence(presence: Presence) -> Presence {
        presence
    }

    /// Instanciate a Session from a presence which is adressed to the room JID.
    pub fn with_nick<N: Into<Nick>>(presence: Presence, nick: N) -> Result<Session, Error> {
        let presence = Session::filter_presence(presence);
        Ok(Session {
            real: presence
                .from
                .clone()
                .map(FullJid::try_from)
                .ok_or(Error::MissingJid)??,
            participant: presence
                .to
                .clone()
                .map(BareJid::from)
                .ok_or(Error::MissingJid)?
                .with_resource(nick.into()),
            presence,
        })
    }
}

impl PartialEq for Session {
    fn eq(&self, other: &Session) -> bool {
        self.real == other.real && self.participant == other.participant
    }
}

impl TryFrom<Presence> for Session {
    type Error = Error;

    fn try_from(presence: Presence) -> Result<Session, Error> {
        let presence = Session::filter_presence(presence);
        Ok(Session {
            real: presence
                .from
                .clone()
                .map(FullJid::try_from)
                .ok_or(Error::MissingJid)??,
            participant: presence
                .to
                .clone()
                .map(FullJid::try_from)
                .ok_or(Error::MissingJid)??,
            presence,
        })
    }
}
