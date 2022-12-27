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

use xmpp_parsers::{presence::Presence, Element, FullJid, Jid};

pub type Nick = String;

/// An occupant session
#[derive(Debug, Clone)]
pub struct Session {
    pub presence: PresenceFull,
}

impl Session {
    /// Ensure presence doesn't contain payloads that would impersonate us
    fn filter_presence(mut presence: PresenceFull) -> PresenceFull {
        presence.payloads.retain(|payload| {
            // TODO: Add a ::is_a method in xmpp-parsers which takes a ref to avoid having to
            // clone, and use this instead.
            // TODO: This method will require knowledge of the domain it's been attributed to be
            // able to strip payloads which use it (e.g., delay, stanza-id).
            // TODO: Finish this list
            !(Element::is(payload, "x", "http://jabber.org/protocol/muc")
                || Element::is(payload, "x", "http://jabber.org/protocol/muc#user")
                || Element::is(payload, "x", "http://jabber.org/protocol/muc#admin")
                || Element::is(payload, "x", "http://jabber.org/protocol/muc#owner")
                || Element::is(payload, "occupant-id", "urn:xmpp:occupant-id:0"))
        });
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

    pub fn fill_presence(&self, presence: &mut Presence) {
        presence.priority = self.presence.priority;
        presence.show = self.presence.show.clone();
        presence.statuses = self.presence.statuses.clone();
        for elem in self.presence.payloads.clone().into_iter() {
            presence.payloads.push(elem);
        }
    }
}

impl PartialEq for Session {
    fn eq(&self, other: &Session) -> bool {
        self.real() == other.real() && self.participant() == other.participant()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::templates::{LOUISE_FULL1, LOUISE_ROOM1_PART};
    use chrono::{FixedOffset, Utc};
    use xmpp_parsers::{
        date::DateTime,
        idle::Idle,
        muc::{Muc, MucUser},
        presence::{Presence, Type as PresenceType},
        Jid,
    };

    #[test]
    fn filter_presence() {
        let idle = Idle {
            since: DateTime(Utc::now().with_timezone(&FixedOffset::east_opt(0).unwrap())),
        };

        let presence = PresenceFull::try_from(
            Presence::new(PresenceType::None)
                .with_from(Jid::Full(LOUISE_FULL1.clone()))
                .with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
                .with_payloads(vec![
                    Muc::new().into(),
                    MucUser {
                        status: vec![],
                        items: vec![],
                    }
                    .into(),
                    idle.clone().into(),
                ]),
        )
        .unwrap();

        let result = PresenceFull::try_from(
            Presence::new(PresenceType::None)
                .with_from(Jid::Full(LOUISE_FULL1.clone()))
                .with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
                .with_payloads(vec![idle.into()]),
        )
        .unwrap();

        assert_eq!(Session::filter_presence(presence), result);
    }
}
