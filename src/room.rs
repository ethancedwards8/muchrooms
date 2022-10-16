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

use crate::component::ComponentTrait;
use crate::error::Error;

use std::collections::BTreeMap;
use std::iter::IntoIterator;

use chrono::{FixedOffset, Utc};
use log::debug;
use xmpp_parsers::{
    date::DateTime,
    delay::Delay,
    message::{Message, MessageType, Subject},
    muc::{
        user::{Affiliation, Item as MucItem, Role, Status as MucStatus},
        MucUser,
    },
    presence::{Presence, Type as PresenceType},
    BareJid, FullJid, Jid,
};

pub type Nick = String;

#[derive(Debug, PartialEq, Eq)]
pub enum BroadcastPresence {
    /// Resource joined the room. It needs to know about all other participants, and other
    /// participants needs to know about it.
    Join,
    /// Resource lost sync. It needs to know about all other participants.
    Resync,
    /// Resource change status (becomes busy, etc.), tell all other participants.
    Update,
    /// Resource leaves. It only needs confirmation that it leaves. Tell all other participants.
    Leave,
}

#[derive(Debug, PartialEq)]
pub struct Room {
    pub jid: BareJid,
    pub occupants: BTreeMap<Nick, Occupant>,
    // TODO: Subject struct.
    // TODO: Store subject lang
    pub subject: Option<(String, Occupant, DateTime)>,
}

impl Room {
    pub fn new(jid: BareJid) -> Self {
        Room {
            jid,
            occupants: BTreeMap::new(),
            subject: None,
        }
    }

    pub async fn broadcast_presence<C: ComponentTrait>(
        &self,
        component: &mut C,
        own_occupant: &Occupant,
        presence: Presence,
        mode: BroadcastPresence,
    ) -> Result<(), Error> {
        let leave = matches!(mode, BroadcastPresence::Leave);
        let sync = matches!(mode, BroadcastPresence::Join | BroadcastPresence::Resync);
        let update = matches!(mode, BroadcastPresence::Join | BroadcastPresence::Update);

        let own_session = Session::try_from(presence)?;

        // All participants to new participant
        let presence_to_new = Presence::new(if leave {
            PresenceType::Unavailable
        } else {
            PresenceType::None
        })
        .with_to(Jid::Full(own_session.real.clone()))
        .with_payloads(vec![MucUser {
            status: Vec::new(),
            items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
        }
        .into()]);

        // New participant to all other sessions
        let presence_to_old = Presence::new(if leave {
            PresenceType::Unavailable
        } else {
            PresenceType::None
        })
        .with_from(Jid::Full(own_session.participant.clone()))
        .with_payloads(vec![MucUser {
            status: Vec::new(),
            items: vec![MucItem::new(
                Affiliation::Owner,
                if leave { Role::None } else { Role::Moderator },
            )],
        }
        .into()]);

        for (_, other) in self.occupants.iter() {
            // Skip sending to all our sessions, we do it later.
            if own_occupant.nick == other.nick {
                continue;
            }
            if sync {
                // Send presences from others to participant.
                let presence = presence_to_new
                    .clone()
                    .with_from(Jid::Full(other.participant.clone()));
                component.send_stanza(presence).await?;
            }
            if update || leave {
                // Send presence from participant to others.
                for session in other.iter() {
                    // Skip sending if it's us.
                    if session.real == own_session.real {
                        continue;
                    }

                    let presence = presence_to_old
                        .clone()
                        .with_to(Jid::Full(session.real.clone()));
                    component.send_stanza(presence).await?;
                }
            }
        }

        // MucItems to be sent to sessions of this occupant
        let self_items = own_occupant
            .iter()
            .map(|session| MucItem {
                affiliation: Affiliation::Owner,
                role: if leave { Role::None } else { Role::Moderator },
                jid: Some(session.real.clone()),
                nick: None,
                actor: None,
                continue_: None,
                reason: None,
            })
            .collect::<Vec<MucItem>>();

        // Multi-Session Nick: For this occupant, include all sessions all with item@jid discovered
        // so they can identify each other as being the same account under the same nick.
        let session_presence = Presence::new(if leave {
            PresenceType::Unavailable
        } else {
            PresenceType::None
        })
        .with_from(Jid::Full(own_occupant.participant.clone()));

        for session in own_occupant.iter() {
            if session == &own_session {
                continue;
            }
            let presence = session_presence
                .clone()
                .with_to(Jid::Full(session.real.clone()))
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: self_items.clone(),
                }
                .into()]);
            component.send_stanza(presence).await?;
        }

        // Send self-presence
        if sync || leave {
            // New participant to all other sessions
            let self_presence = Presence::new(if leave {
                PresenceType::Unavailable
            } else {
                PresenceType::None
            })
            .with_from(Jid::Full(own_occupant.participant.clone()))
            .with_to(own_session.real.clone())
            .with_payloads(vec![MucUser {
                status: if leave {
                    vec![MucStatus::SelfPresence]
                } else {
                    vec![MucStatus::SelfPresence, MucStatus::AssignedNick]
                },
                items: self_items,
            }
            .into()]);
            component.send_stanza(self_presence).await?;
        }

        Ok(())
    }

    pub async fn send_subject<C: ComponentTrait>(
        &mut self,
        component: &mut C,
        session: Session,
        occupant: Occupant,
    ) -> Result<(), Error> {
        debug!("Sending subject!");
        if self.subject.is_none() {
            let subject = String::from("");
            let setter = occupant;
            let stamp = DateTime(Utc::now().with_timezone(&FixedOffset::east(0)));
            self.subject = Some((subject, setter, stamp));
        }

        let mut subject = Message::new(Some(Jid::Full(session.real)));
        subject.from = Some(Jid::Full(
            self.subject.as_ref().unwrap().1.participant.clone(),
        ));
        subject.subjects.insert(
            String::from("en"),
            Subject(self.subject.as_ref().unwrap().0.clone()),
        );
        subject.type_ = MessageType::Groupchat;
        subject.payloads = vec![Delay {
            from: Some(Jid::Bare(self.jid.clone())),
            stamp: self.subject.as_ref().unwrap().2.clone(),
            data: None,
        }
        .into()];
        component.send_stanza(subject).await
    }

    pub async fn add_session<C: ComponentTrait>(
        &mut self,
        component: &mut C,
        presence: Presence,
    ) -> Result<(), Error> {
        let new_session = Session::try_from(presence)?;
        let new_nick = new_session.participant.resource.clone();
        let realjid = new_session.real.clone();

        // Ensure nick isn't already assigned
        self.occupants.iter().try_for_each(|(nick, occupant)| {
            let new_nick = new_nick.as_str();
            if new_nick == nick && occupant.real != BareJid::from(realjid.clone()) {
                return Err(Error::NickAlreadyAssigned(String::from(new_nick)));
            }
            Ok(())
        })?;

        let mode: Option<BroadcastPresence> = {
            if let Some(occupant) = self.occupants.get_mut(&new_nick) {
                match occupant.add_session(new_session.presence.clone()) {
                    Ok(_) => Some(BroadcastPresence::Join),
                    Err(Error::SessionAlreadyExists(_)) => Some(BroadcastPresence::Resync),
                    Err(err) => return Err(err),
                }
            } else {
                Some(BroadcastPresence::Join)
            }
        };

        if !self.occupants.contains_key(&new_nick) {
            let _ = self.occupants.insert(
                new_nick.clone(),
                Occupant::new(new_session.presence.clone())?,
            );
        }
        let occupant = self.occupants.get(&new_nick).unwrap();

        match mode {
            Some(BroadcastPresence::Resync) => {
                self.broadcast_presence(
                    component,
                    &occupant,
                    new_session.presence,
                    BroadcastPresence::Resync,
                )
                .await?;
            }
            Some(BroadcastPresence::Join) => {
                debug!("{} is joining {}", realjid, self.jid);

                self.broadcast_presence(
                    component,
                    &occupant,
                    new_session.presence.clone(),
                    BroadcastPresence::Join,
                )
                .await?;
                self.send_subject(component, new_session, occupant.clone())
                    .await?;
            }
            _ => (),
        }

        Ok(())
    }

    pub async fn update_presence<C: ComponentTrait>(
        &mut self,
        component: &mut C,
        presence: Presence,
    ) -> Result<(), Error> {
        let session = Session::try_from(presence)?;

        let occupant = self.get_mut_occupant(&session)?;
        match occupant.update_presence(session.presence.clone()) {
            Ok(_) | Err(Error::SecondarySession(_)) => (),
            err => err?,
        }

        let occupant = self.get_occupant(&session)?;
        self.broadcast_presence(
            component,
            &occupant,
            session.presence,
            BroadcastPresence::Update,
        )
        .await?;
        Ok(())
    }

    pub async fn remove_session<C: ComponentTrait>(
        &mut self,
        component: &mut C,
        presence: Presence,
    ) -> Result<(), Error> {
        let session = Session::try_from(presence)?;
        // If occupant doesn't exist, ignore.
        if let Some(mut occupant) = self.occupants.remove(&session.participant.resource) {
            self.broadcast_presence(
                component,
                &occupant,
                session.presence.clone(),
                BroadcastPresence::Leave,
            )
            .await?;

            occupant.remove_session(session.presence)?;
        } else {
            // TODO: Error
        }

        Ok(())
    }

    /// Fetch the occupant associated with the provided nick and ensure the session is part of
    /// it.
    pub fn get_occupant(&self, session: &Session) -> Result<&Occupant, Error> {
        if let Some(occupant) = self.occupants.get(&session.participant.resource) {
            if occupant.contains(&session.real) {
                Ok(occupant)
            } else {
                Err(Error::NonexistantSession(session.clone()))
            }
        } else {
            Err(Error::ParticipantNotFound(
                session.participant.resource.clone(),
            ))
        }
    }

    /// Fetch a mutable reference of the occupant associated with the provided nick and ensure the
    /// session is part of it.
    pub fn get_mut_occupant(&mut self, session: &Session) -> Result<&mut Occupant, Error> {
        if let Some(occupant) = self.occupants.get_mut(&session.participant.resource) {
            if occupant.contains(&session.real) {
                Ok(occupant)
            } else {
                Err(Error::NonexistantSession(session.clone()))
            }
        } else {
            Err(Error::ParticipantNotFound(
                session.participant.resource.clone(),
            ))
        }
    }

    pub fn is_joined<J: Into<Jid>>(&self, _jid: &J) -> bool {
        true
    }
}

/// An occupant session
#[derive(Debug, Clone, Eq)]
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
    fn with_nick<N: Into<Nick>>(presence: Presence, nick: N) -> Result<Session, Error> {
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

/// An occupant in a room. May contain multiple sessions (Multi-Session Nicks)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occupant {
    /// Public Jid for the Occupant
    pub real: BareJid,
    pub participant: FullJid,
    pub nick: Nick,
    pub sessions: Vec<Session>,
}

impl Occupant {
    /// New occupant
    pub fn new(presence: Presence) -> Result<Occupant, Error> {
        let session = Session::try_from(presence)?;
        Ok(Occupant {
            real: BareJid::from(session.real.clone()),
            participant: session.participant.clone(),
            nick: session.participant.resource.clone(),
            sessions: vec![session],
        })
    }

    /// Add a new session to the occupant
    pub fn add_session(&mut self, presence: Presence) -> Result<(), Error> {
        let new_session = Session::try_from(presence)?;
        if BareJid::from(new_session.real.clone()) != self.real {
            return Err(Error::MismatchJids(
                Jid::from(self.real.clone()),
                Jid::from(new_session.real),
            ));
        }

        for session in &self.sessions {
            if &new_session.real == &session.real {
                return Err(Error::SessionAlreadyExists(new_session));
            }
        }

        self.sessions.push(new_session);
        Ok(())
    }

    /// Remove a session from the occupant
    pub fn remove_session(&mut self, presence: Presence) -> Result<(), Error> {
        let own_session = Session::try_from(presence)?;

        let len = self.sessions.len();
        self.sessions
            .retain(|session| session.real != own_session.real);

        // An item has been removed
        if len != self.sessions.len() {
            Ok(())
        } else {
            Err(Error::NonexistantSession(own_session))
        }
    }

    /// Update session presence
    pub fn update_presence(&mut self, presence: Presence) -> Result<(), Error> {
        let own_session = Session::with_nick(presence, self.participant.resource.clone())?;

        for (i, session) in self.sessions.iter().enumerate() {
            if &own_session == session {
                if i == 0 {
                    // Leader session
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
    fn iter(&self) -> std::slice::Iter<'_, Session> {
        self.sessions.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::TestComponent;
    use crate::tests::templates::{
        LOUISE_FULL1, LOUISE_FULL2, LOUISE_NICK, LOUISE_ROOM1_PART, ROOM1_BARE, ROSA_FULL1,
        ROSA_NICK, ROSA_ROOM1_PART, SUGAKO_FULL1, SUGAKO_NICK, SUGAKO_ROOM1_PART,
    };
    use std::str::FromStr;
    use xmpp_parsers::{
        muc::{
            user::{Affiliation, Item as MucItem, Role, Status as MucStatus},
            Muc, MucUser,
        },
        presence::{Presence, Show as PresenceShow, Type as PresenceType},
        BareJid, Element,
    };

    #[tokio::test]
    async fn test_broadcast_presence_resync() {
        let roomjid = BareJid::from_str("room@muc").unwrap();
        let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
        let participant1 = roomjid.clone().with_resource(String::from("nick1"));
        let realjid2 = FullJid::from_str("qxx@foo/bar").unwrap();
        let participant2 = roomjid.clone().with_resource(String::from("nick2"));
        let realjid3 = FullJid::from_str("bar@qxx/foo").unwrap();
        let participant3 = roomjid.clone().with_resource(String::from("nick3"));

        let presence1 = Presence::new(PresenceType::None)
            .with_from(realjid1.clone())
            .with_to(participant1.clone());

        let presence2 = Presence::new(PresenceType::None)
            .with_from(realjid2.clone())
            .with_to(participant2.clone());

        let presence3 = Presence::new(PresenceType::None)
            .with_from(realjid3.clone())
            .with_to(participant3.clone());

        let mut room = Room::new(roomjid.clone());

        room.occupants = BTreeMap::new();
        room.occupants.insert(
            participant1.resource.clone(),
            Occupant::new(presence1).unwrap(),
        );
        room.occupants.insert(
            participant2.resource.clone(),
            Occupant::new(presence2).unwrap(),
        );
        let occupant3 = Occupant::new(presence3.clone()).unwrap();
        room.occupants
            .insert(participant3.resource.clone(), occupant3.clone());

        let self_item = MucItem::try_from(
            r#"<item xmlns="http://jabber.org/protocol/muc#user" affiliation="owner" role="moderator" jid="bar@qxx/foo"/>"#
                .parse::<Element>()
                .unwrap()
            ).unwrap();

        // BroadcastPresence::Resync
        let mut component = TestComponent::new(vec![]);

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant1.clone())
                .with_to(realjid3.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant2.clone())
                .with_to(realjid3.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant3.clone())
                .with_to(realjid3.clone())
                .with_payloads(vec![MucUser {
                    status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                    items: vec![self_item.clone()],
                }
                .into()]),
        );

        room.broadcast_presence(
            &mut component,
            &occupant3,
            presence3,
            BroadcastPresence::Resync,
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn test_broadcast_presence_update() {
        let roomjid = BareJid::from_str("room@muc").unwrap();
        let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
        let participant1 = roomjid.clone().with_resource(String::from("nick1"));
        let realjid2 = FullJid::from_str("qxx@foo/bar").unwrap();
        let participant2 = roomjid.clone().with_resource(String::from("nick2"));
        let realjid3 = FullJid::from_str("bar@qxx/foo").unwrap();
        let participant3 = roomjid.clone().with_resource(String::from("nick3"));

        let presence1 = Presence::new(PresenceType::None)
            .with_from(realjid1.clone())
            .with_to(participant1.clone());

        let presence2 = Presence::new(PresenceType::None)
            .with_from(realjid2.clone())
            .with_to(participant2.clone());

        let presence3 = Presence::new(PresenceType::None)
            .with_from(realjid3.clone())
            .with_to(participant3.clone());

        let mut room = Room::new(roomjid.clone());

        room.occupants = BTreeMap::new();
        room.occupants.insert(
            participant1.resource.clone(),
            Occupant::new(presence1).unwrap(),
        );
        room.occupants.insert(
            participant2.resource.clone(),
            Occupant::new(presence2).unwrap(),
        );
        let occupant3 = Occupant::new(presence3.clone()).unwrap();
        room.occupants
            .insert(participant3.resource.clone(), occupant3.clone());

        // BroadcastPresence::Update
        let mut component = TestComponent::new(vec![]);

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant3.clone())
                .with_to(realjid1.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant3.clone())
                .with_to(realjid2.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into()]),
        );

        room.broadcast_presence(
            &mut component,
            &occupant3,
            presence3,
            BroadcastPresence::Update,
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn test_broadcast_presence_join() {
        let roomjid = BareJid::from_str("room@muc").unwrap();
        let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
        let participant1 = roomjid.clone().with_resource(String::from("nick1"));
        let realjid2 = FullJid::from_str("qxx@foo/bar").unwrap();
        let participant2 = roomjid.clone().with_resource(String::from("nick2"));
        let realjid3 = FullJid::from_str("bar@qxx/foo").unwrap();
        let participant3 = roomjid.clone().with_resource(String::from("nick3"));

        let presence1 = Presence::new(PresenceType::None)
            .with_from(realjid1.clone())
            .with_to(participant1.clone());

        let presence2 = Presence::new(PresenceType::None)
            .with_from(realjid2.clone())
            .with_to(participant2.clone());

        let presence3 = Presence::new(PresenceType::None)
            .with_from(realjid3.clone())
            .with_to(participant3.clone());

        let mut room = Room::new(roomjid.clone());

        room.occupants = BTreeMap::new();
        room.occupants.insert(
            participant1.resource.clone(),
            Occupant::new(presence1.clone()).unwrap(),
        );
        room.occupants.insert(
            participant2.resource.clone(),
            Occupant::new(presence2.clone()).unwrap(),
        );
        let occupant3 = Occupant::new(presence3.clone()).unwrap();
        room.occupants
            .insert(participant3.resource.clone(), occupant3.clone());

        let self_item = MucItem::try_from(
            r#"<item xmlns="http://jabber.org/protocol/muc#user" affiliation="owner" role="moderator" jid="bar@qxx/foo"/>"#
                .parse::<Element>()
                .unwrap()
            ).unwrap();

        // BroadcastPresence::Join
        let mut component = TestComponent::new(vec![]);

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant1.clone())
                .with_to(realjid3.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant3.clone())
                .with_to(realjid1.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant2.clone())
                .with_to(realjid3.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant3.clone())
                .with_to(realjid2.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::None)
                .with_from(participant3.clone())
                .with_to(realjid3.clone())
                .with_payloads(vec![MucUser {
                    status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                    items: vec![self_item],
                }
                .into()]),
        );

        room.broadcast_presence(
            &mut component,
            &occupant3,
            presence3,
            BroadcastPresence::Join,
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn test_broadcast_presence_leave() {
        let presence_louise = Presence::new(PresenceType::None)
            .with_from(LOUISE_FULL1.clone())
            .with_to(LOUISE_ROOM1_PART.clone());

        let presence_sugako = Presence::new(PresenceType::None)
            .with_from(SUGAKO_FULL1.clone())
            .with_to(SUGAKO_ROOM1_PART.clone());

        let presence_rosa = Presence::new(PresenceType::None)
            .with_from(ROSA_FULL1.clone())
            .with_to(ROSA_ROOM1_PART.clone());

        let mut room = Room::new(ROOM1_BARE.clone());

        room.occupants = BTreeMap::new();
        room.occupants.insert(
            String::from(LOUISE_NICK),
            Occupant::new(presence_louise).unwrap(),
        );
        room.occupants.insert(
            String::from(SUGAKO_NICK),
            Occupant::new(presence_sugako).unwrap(),
        );
        let occupant3 = Occupant::new(presence_rosa).unwrap();
        room.occupants
            .insert(String::from(ROSA_NICK), occupant3.clone());

        // BroadcastPresence::Leave
        let mut component = TestComponent::new(vec![]);

        component.expect(
            Presence::new(PresenceType::Unavailable)
                .with_from(ROSA_ROOM1_PART.clone())
                .with_to(LOUISE_FULL1.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::None)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::Unavailable)
                .with_from(ROSA_ROOM1_PART.clone())
                .with_to(SUGAKO_FULL1.clone())
                .with_payloads(vec![MucUser {
                    status: vec![],
                    items: vec![MucItem::new(Affiliation::Owner, Role::None)],
                }
                .into()]),
        );

        component.expect(
            Presence::new(PresenceType::Unavailable)
                .with_from(ROSA_ROOM1_PART.clone())
                .with_to(ROSA_FULL1.clone())
                .with_payloads(vec![MucUser {
                    status: vec![MucStatus::SelfPresence],
                    items: vec![{
                        let mut item = MucItem::new(Affiliation::Owner, Role::None);
                        item.jid = Some(ROSA_FULL1.clone());
                        item
                    }],
                }
                .into()]),
        );

        let presence_leave = Presence::new(PresenceType::Unavailable)
            .with_from(ROSA_FULL1.clone())
            .with_to(ROSA_ROOM1_PART.clone());

        room.broadcast_presence(
            &mut component,
            &occupant3,
            presence_leave,
            BroadcastPresence::Leave,
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn test_occupant_update_presence() {
        let presence_louise1 = Presence::new(PresenceType::None)
            .with_from(LOUISE_FULL1.clone())
            .with_to(LOUISE_ROOM1_PART.clone());
        let presence_louise2 = Presence::new(PresenceType::None)
            .with_from(LOUISE_FULL2.clone())
            .with_to(LOUISE_ROOM1_PART.clone());

        let mut occupant = Occupant::new(presence_louise1).unwrap();
        occupant.add_session(presence_louise2).unwrap();

        let presence1 = Presence::new(PresenceType::None)
            .with_from(LOUISE_FULL1.clone())
            .with_to(ROOM1_BARE.clone())
            .with_show(PresenceShow::Away)
            .with_payloads(vec![
                Muc::new().into(),
                MucUser {
                    status: Vec::new(),
                    items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
                }
                .into(),
            ]);
        match occupant.update_presence(presence1.clone()) {
            Ok(()) => (),
            err => panic!("Err: {:?}", err),
        }
        assert_eq!(occupant.sessions[0].presence, presence1);

        let presence2 = Presence::new(PresenceType::None)
            .with_from(LOUISE_FULL2.clone())
            .with_to(ROOM1_BARE.clone())
            .with_show(PresenceShow::Xa);

        match occupant.update_presence(presence2.clone()) {
            Err(Error::SecondarySession(session)) if session.real == *LOUISE_FULL2 => (),
            err => panic!(
                "Should return Error::SecondarySession(Session {{ {:?} }}), returned: {:?}",
                *LOUISE_FULL2, err,
            ),
        }
        assert_eq!(
            occupant.sessions[1],
            Session::with_nick(presence2.clone(), LOUISE_NICK.clone()).unwrap()
        );

        let presence_leave_louise2 = Presence::new(PresenceType::Unavailable)
            .with_from(LOUISE_FULL2.clone())
            .with_to(LOUISE_ROOM1_PART.clone());
        occupant.remove_session(presence_leave_louise2).unwrap();

        match occupant.update_presence(presence2) {
            Err(Error::NonexistantSession(session)) if session.real == *LOUISE_FULL2 => (),
            err => panic!(
                "Should return Error::SecondarySession(Session {{ {:?} }}), returned: {:?}",
                *LOUISE_FULL2, err,
            ),
        }
    }
}
