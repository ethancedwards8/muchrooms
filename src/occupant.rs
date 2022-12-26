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
use crate::session::{Nick, Session};

use std::iter::IntoIterator;

use xmpp_parsers::{BareJid, FullJid, Jid};

/// An occupant in a room. May contain multiple sessions (Multi-Session Nicks)
#[derive(Debug, Clone, PartialEq)]
pub struct Occupant {
    /// Public Jid for the Occupant
    pub real: BareJid,
    pub participant: FullJid,
    pub nick: Nick,
    pub sessions: Vec<Session>,
}

impl Occupant {
    /// New occupant
    pub fn new(presence: PresenceFull) -> Result<Occupant, Error> {
        let participant = presence.to.clone().map(FullJid::try_from).unwrap().unwrap();
        let session = Session::try_from(presence)?;
        Ok(Occupant {
            real: BareJid::from(session.real().clone()),
            nick: participant.resource.clone(),
            participant: participant,
            sessions: vec![session],
        })
    }

    /// Return the primary session used in MSN context
    // TODO: Criteria for primary session may change later on.
    pub fn get_primary_session(&self) -> &Session {
        &self.sessions[0]
    }

    /// Add a new session to the occupant
    pub fn add_session(&mut self, presence: PresenceFull) -> Result<(), Error> {
        let new_session = Session::try_from(presence)?;
        if BareJid::from(new_session.real().clone()) != self.real {
            return Err(Error::MismatchJids(
                Jid::from(self.real.clone()),
                Jid::from(new_session.real().clone()),
            ));
        }

        for session in &self.sessions {
            if new_session.real() == session.real() {
                return Err(Error::SessionAlreadyExists(new_session));
            }
        }

        self.sessions.push(new_session);
        Ok(())
    }

    /// Remove a session from the occupant
    pub fn remove_session(&mut self, presence: PresenceFull) -> Result<(), Error> {
        let own_session = Session::try_from(presence)?;

        let len = self.sessions.len();
        self.sessions
            .retain(|session| session.real() != own_session.real());

        // An item has been removed
        if len != self.sessions.len() {
            Ok(())
        } else {
            Err(Error::NonexistantSession(own_session))
        }
    }

    /// Update session presence
    pub fn update_presence(&mut self, presence: PresenceFull) -> Result<(), Error> {
        let own_session = Session::try_from(presence)?;

        for (i, session) in self.sessions.iter().enumerate() {
            if &own_session == session {
                if i == 0 {
                    // Primary session
                    self.sessions[0] = own_session;
                    return Ok(());
                }
                return Err(Error::SecondarySession(own_session));
            }
        }

        Err(Error::NonexistantSession(own_session))
    }

    /// Return whether a Jid matches the occupant. If FullJid, compare with each session, otherwise
    /// see if the BareJid matches.
    // TODO: We may want to split checking for Bare/Full as this can be error prone
    pub fn contains<J: Into<Jid>>(&self, _jid: &J) -> bool {
        true
    }
}

impl IntoIterator for Occupant {
    type Item = Session;
    type IntoIter = std::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.sessions.into_iter()
    }
}

impl Occupant {
    pub fn iter(&self) -> std::slice::Iter<'_, Session> {
        self.sessions.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::templates::{
        LOUISE_FULL1, LOUISE_FULL2, LOUISE_NICK, LOUISE_ROOM1_PART, ROOM1_BARE,
    };
    use xmpp_parsers::{
        muc::{
            user::{Affiliation, Item as MucItem, Role},
            Muc, MucUser,
        },
        presence::{Presence, Show as PresenceShow, Type as PresenceType},
    };

    #[tokio::test]
    async fn test_occupant_update_presence() {
        let presence_louise1 = PresenceFull::try_from(
            Presence::new(PresenceType::None)
                .with_from(LOUISE_FULL1.clone())
                .with_to(LOUISE_ROOM1_PART.clone()),
        )
        .unwrap();
        let presence_louise2 = PresenceFull::try_from(
            Presence::new(PresenceType::None)
                .with_from(LOUISE_FULL2.clone())
                .with_to(LOUISE_ROOM1_PART.clone()),
        )
        .unwrap();

        let mut occupant = Occupant::new(presence_louise1).unwrap();
        occupant.add_session(presence_louise2).unwrap();

        let presence1 = PresenceFull::try_from(
            Presence::new(PresenceType::None)
                .with_from(LOUISE_FULL1.clone())
                .with_to(LOUISE_ROOM1_PART.clone())
                .with_show(PresenceShow::Away)
                .with_payloads(vec![
                    Muc::new().into(),
                    MucUser {
                        status: Vec::new(),
                        items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                    }
                    .into(),
                ]),
        )
        .unwrap();

        match occupant.update_presence(presence1.clone()) {
            Ok(()) => (),
            err => panic!("Err: {:?}", err),
        }

        assert_eq!(occupant.sessions[0].presence, presence1);

        let presence2 = PresenceFull::try_from(
            Presence::new(PresenceType::None)
                .with_from(LOUISE_FULL2.clone())
                .with_to(LOUISE_ROOM1_PART.clone())
                .with_show(PresenceShow::Xa),
        )
        .unwrap();

        match occupant.update_presence(presence2.clone()) {
            Err(Error::SecondarySession(session)) if session.real() == &*LOUISE_FULL2 => (),
            err => panic!(
                "Should return Error::SecondarySession(Session {{ {:?} }}), returned: {:?}",
                *LOUISE_FULL2, err,
            ),
        }
        assert_eq!(
            occupant.sessions[1],
            Session::try_from(presence2.clone()).unwrap()
        );

        let presence_leave_louise2 = PresenceFull::try_from(
            Presence::new(PresenceType::Unavailable)
                .with_from(LOUISE_FULL2.clone())
                .with_to(LOUISE_ROOM1_PART.clone()),
        )
        .unwrap();
        occupant.remove_session(presence_leave_louise2).unwrap();

        match occupant.update_presence(presence2) {
            Err(Error::NonexistantSession(session)) if session.real() == &*LOUISE_FULL2 => (),
            err => panic!(
                "Should return Error::SecondarySession(Session {{ {:?} }}), returned: {:?}",
                *LOUISE_FULL2, err,
            ),
        }
    }
}
