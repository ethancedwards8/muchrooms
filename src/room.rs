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
use crate::occupant::Occupant;
use crate::presence::PresenceFull;
use crate::session::{Nick, Session};

use std::collections::BTreeMap;

use chrono::{FixedOffset, Utc};
use log::debug;
use tokio_xmpp::parsers::{
	date::DateTime,
	delay::Delay,
	jid::{BareJid, FullJid, Jid},
	message::{Lang, Message, MessageType},
	muc::{
		MucUser,
		user::{Affiliation, Item as MucItem, Role, Status as MucStatus},
	},
	presence::{Presence, Type as PresenceType},
};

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
		presence: PresenceFull,
		mode: BroadcastPresence,
		with_nick: Option<&str>,
	) -> Result<(), Error> {
		let leave = matches!(mode, BroadcastPresence::Leave);
		let sync = matches!(mode, BroadcastPresence::Join | BroadcastPresence::Resync);
		let update = matches!(mode, BroadcastPresence::Join | BroadcastPresence::Update);

		let own_session = Session::try_from(presence)?;
		let own_session_is_primary = own_occupant.get_primary_session() == &own_session;

		// All participants to new participant
		let presence_to_new = Presence::new(if leave {
			PresenceType::Unavailable
		} else {
			PresenceType::None
		})
		.with_to(FullJid::from(own_session.real().clone()))
		.with_payloads(vec![
			MucUser {
				status: Vec::new(),
				items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
				decline: None,
				invite: None,
			}
			.into(),
		]);

		// New participant to all other sessions
		let mut presence_to_old = Presence::new(if leave {
			PresenceType::Unavailable
		} else {
			PresenceType::None
		})
		.with_from(FullJid::from(own_occupant.participant.clone()))
		.with_payloads(vec![
			MucUser {
				status: {
					#[allow(clippy::redundant_pattern_matching)]
					if let Some(_) = with_nick {
						vec![MucStatus::NewNick]
					} else {
						vec![]
					}
				},
				items: vec![{
					if let Some(newnick) = with_nick {
						MucItem::new(
							Affiliation::Owner,
							if leave { Role::None } else { Role::Moderator },
						)
						.with_nick(newnick)
					} else {
						MucItem::new(
							Affiliation::Owner,
							if leave { Role::None } else { Role::Moderator },
						)
					}
				}],
				decline: None,
				invite: None,
			}
			.into(),
		]);

		// Populate presence with newly received payloads
		own_session.fill_presence(&mut presence_to_old);

		for (_, other) in self.occupants.iter() {
			// Skip sending to all our sessions, we do it later.
			if own_occupant.nick == other.nick {
				continue;
			}
			if sync {
				// Send presences from others to participant.
				let presence = presence_to_new
					.clone()
					.with_from(FullJid::from(other.participant.clone()));
				component.send_stanza(presence).await?;
			}
			if update || leave {
				// Send presence from participant to others.
				for session in other.iter() {
					// Skip sending if it's us.
					if session.real() == own_session.real() {
						continue;
					}
					// If own_session is leaving, and it is not the primary
					// session, don't advertize the leave.
					if leave && !own_session_is_primary {
						continue;
					}

					let presence = presence_to_old
						.clone()
						.with_to(FullJid::from(session.real().clone()));

					if other.real == own_occupant.real {
						let presence = presence_to_old
							.clone()
							.with_to(FullJid::from(session.real().clone()))
							.with_payloads(vec![
								MucUser {
									status: {
										#[allow(clippy::redundant_pattern_matching)]
										if let Some(_) = with_nick {
											vec![MucStatus::NewNick]
										} else {
											vec![]
										}
									},
									items: vec![{
										if let Some(newnick) = with_nick {
											MucItem::new(
												Affiliation::Owner,
												if leave { Role::None } else { Role::Moderator },
											)
											.with_nick(newnick)
											.with_jid(own_session.real().clone())
										} else {
											MucItem::new(
												Affiliation::Owner,
												if leave { Role::None } else { Role::Moderator },
											)
										}
									}],
									decline: None,
									invite: None,
								}
								.into(),
							]);
						component.send_stanza(presence).await?;
					} else {
						component.send_stanza(presence).await?;
					}
				}
			}
		}

		// MucItems to be sent to sessions of this occupant
		let self_items = own_occupant
			.iter()
			.map(|session| MucItem {
				affiliation: Affiliation::Owner,
				role: if leave && session == &own_session {
					Role::None
				} else {
					Role::Moderator
				},
				jid: Some(session.real().clone()),
				nick: if leave {
					with_nick.map(String::from)
				} else {
					None
				},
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
		.with_from(FullJid::from(own_occupant.participant.clone()));

		for session in own_occupant.iter() {
			if session == &own_session {
				continue;
			}
			let presence = session_presence
				.clone()
				.with_to(FullJid::from(session.real().clone()))
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: self_items.clone(),
						decline: None,
						invite: None,
					}
					.into(),
				]);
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
			.with_from(FullJid::from(own_occupant.participant.clone()))
			.with_to(own_session.real().clone())
			.with_payloads(vec![
				MucUser {
					status: if leave {
						#[allow(clippy::redundant_pattern_matching)]
						if let Some(_) = with_nick {
							vec![MucStatus::SelfPresence, MucStatus::NewNick]
						} else {
							vec![MucStatus::SelfPresence]
						}
					} else {
						vec![MucStatus::SelfPresence, MucStatus::AssignedNick]
					},
					items: self_items,
					decline: None,
					invite: None,
				}
				.into(),
			]);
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
			let stamp = DateTime(Utc::now().with_timezone(&FixedOffset::east_opt(0).unwrap()));
			self.subject = Some((subject, setter, stamp));
		}

		let recipient: Jid = FullJid::from(session.real().clone()).into();
		let mut subjectmsg = Message::new(Some(recipient));
		subjectmsg.from = Some(Jid::from(
			self.subject.as_ref().unwrap().1.participant.clone(),
		));
		subjectmsg.subjects.insert(
			Lang(String::from("en")),
			self.subject.as_ref().unwrap().0.clone(),
		);
		subjectmsg.type_ = MessageType::Groupchat;
		subjectmsg.payloads = vec![
			Delay {
				from: Some(BareJid::from(self.jid.clone()).into()),
				stamp: self.subject.as_ref().unwrap().2.clone(),
				data: None,
			}
			.into(),
		];
		component.send_stanza(subjectmsg).await
	}

	pub async fn add_session<C: ComponentTrait>(
		&mut self,
		component: &mut C,
		presence: PresenceFull,
	) -> Result<(), Error> {
		let new_session = Session::try_from(presence)?;
		let new_nick = new_session.participant().resource().to_string();
		let realjid = new_session.real().clone();

		// Ensure nick isn't already assigned
		self.occupants.iter().try_for_each(|(nick, occupant)| {
			let new_nick = new_nick.as_str();
			if new_nick == nick && occupant.real != BareJid::from(realjid.to_bare()) {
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
					occupant,
					new_session.presence,
					BroadcastPresence::Resync,
					None,
				)
				.await?;
			}
			Some(BroadcastPresence::Join) => {
				debug!("{} is joining {}", realjid, self.jid);

				self.broadcast_presence(
					component,
					occupant,
					new_session.presence.clone(),
					BroadcastPresence::Join,
					None,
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
		presence: PresenceFull,
	) -> Result<(), Error> {
		let session = Session::try_from(presence)?;

		let occupant = self.get_mut_occupant(&session)?;
		match occupant.update_presence(session.presence.clone()) {
			Ok(_) => (),
			err => err?,
		}

		let occupant = self.get_occupant(&session)?;
		self.broadcast_presence(
			component,
			occupant,
			session.presence,
			BroadcastPresence::Update,
			None,
		)
		.await
	}

	/// Change participant nickname.
	/// When reaching here, it has already been established that the requesting session comes from
	/// somebody who is joined. The passed session has the newnick in its participant JID.
	pub async fn change_nickname<C: ComponentTrait>(
		&mut self,
		component: &mut C,
		joined_session: Session,
		new_session: Session,
	) -> Result<(), Error> {
		let oldnick = joined_session.participant().resource().to_string();
		let newnick = new_session.participant().resource().to_string();
		let bare = BareJid::from(new_session.real().to_bare());

		let mut merge = false;
		for (nick, occupant) in self.occupants.iter_mut() {
			if *nick == newnick {
				if occupant.real != bare {
					return Err(Error::NickAlreadyAssigned(String::from(newnick)));
				} else {
					merge = true;
					break;
				}
			}
		}

		// Send unavailable for current session to everyone

		self.broadcast_presence(
			component,
			self.get_occupant(&joined_session)?,
			joined_session.presence.clone(),
			BroadcastPresence::Leave,
			Some(&String::from(newnick.clone())),
		)
		.await?;

		// Remove old session
		match self.get_mut_occupant(&joined_session) {
			Ok(occupant) => {
				occupant.remove_session(joined_session.presence.clone())?;
				if occupant.iter().len() == 0 {
					let _ = self.occupants.remove(&oldnick);
				}
			}
			_ => unreachable!(),
		}

		if merge {
			// Merge the new session
			match self.get_mut_occupant(&new_session) {
				Ok(occupant) => occupant.add_session(new_session.presence.clone())?,
				_ => unreachable!(), // We've already established that the occupant existed.
			}
		} else {
			// Nickname isn't present already in the room. Create new occupant.
			let occupant = Occupant::new(new_session.presence.clone())?;
			self.occupants.insert(newnick.to_string(), occupant);
		}

		// Send available for new session to everyone

		let presence_join = Presence::new(PresenceType::None)
			.with_from(FullJid::from(new_session.participant().clone()));

		let presence_join_to_others = presence_join.clone().with_payloads(vec![
			MucUser {
				status: vec![],
				items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
				decline: None,
				invite: None,
			}
			.into(),
		]);

		let occupant = self.get_occupant(&new_session)?;
		let mucuser = MucUser {
			status: vec![],
			items: {
				occupant
					.iter()
					.map(|session| {
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(session.real().clone())
					})
					.collect::<Vec<_>>()
			},
			decline: None,
			invite: None,
		};

		for (nick, occupant) in self.occupants.iter() {
			for session in occupant.iter() {
				// Self occupant
				if *nick == newnick {
					if session.real() == new_session.real() {
						// Self session
						let mut mucuser = mucuser.clone();
						mucuser.status = vec![MucStatus::SelfPresence];

						component
							.send_stanza(
								presence_join
									.clone()
									.with_to(FullJid::from(session.real().clone()))
									.with_payloads(vec![mucuser.clone().into()]),
							)
							.await?;
					} else {
						// Self occupant, other sessions
						component
							.send_stanza(
								presence_join
									.clone()
									.with_to(FullJid::from(session.real().clone()))
									.with_payloads(vec![mucuser.clone().into()]),
							)
							.await?;
					}
				} else {
					// Other occupants' sessions
					component
						.send_stanza(
							presence_join_to_others
								.clone()
								.with_to(FullJid::from(session.real().clone())),
						)
						.await?;
				}
			}
		}

		Ok(())
	}

	pub async fn remove_session<C: ComponentTrait>(
		&mut self,
		component: &mut C,
		presence: PresenceFull,
	) -> Result<(), Error> {
		let session = Session::try_from(presence)?;
		// If occupant doesn't exist, ignore.
		let nick = session.participant().resource().to_string();
		if let Some(mut occupant) = self.occupants.remove(&nick) {
			self.broadcast_presence(
				component,
				&occupant,
				session.presence.clone(),
				BroadcastPresence::Leave,
				None,
			)
			.await?;

			occupant.remove_session(session.presence.clone())?;
			if occupant.iter().len() > 0 {
				let _ = self
					.occupants
					.insert(session.participant().resource().to_string(), occupant);
			}
		} else {
			// TODO: Error
		}

		Ok(())
	}

	/// Fetch the session associated with the requesting realjid.
	pub fn find_session(&self, requested_session: &Session) -> Result<Session, Error> {
		// Go through all occupants, find if the session exists. If so return this occupant
		for (_nick, occupant) in self.occupants.iter() {
			#[allow(clippy::redundant_pattern_matching)]
			if let Ok(joined_session) = occupant.find_session(requested_session) {
				return Ok(joined_session);
			}
		}

		Err(Error::NonexistantSession)
	}

	/// Fetch the occupant associated with the provided nick and ensure the session is part of
	/// it.
	/// .
	/// Fetch the occupant associated with the requesting realjid.
	pub fn get_occupant(&self, session: &Session) -> Result<&Occupant, Error> {
		// Go through all occupants, find if the session exists. If so return this occupant
		for (_nick, occupant) in self.occupants.iter() {
			#[allow(clippy::redundant_pattern_matching)]
			if let Ok(_) = occupant.find_session(session) {
				return Ok(occupant);
			}
		}

		Err(Error::NonexistantSession)
	}

	/// Fetch a mutable reference of the occupant associated with the provided nick and ensure the
	/// session is part of it.
	/// .
	/// Fetch a mutable reference to the occupant associated with the requesting realjid.
	pub fn get_mut_occupant(&mut self, session: &Session) -> Result<&mut Occupant, Error> {
		if let Some(occupant) = self
			.occupants
			.get_mut(&session.participant().resource().to_string())
		{
			if occupant.contains(session.real()) {
				Ok(occupant)
			} else {
				Err(Error::NonexistantSession)
			}
		} else {
			Err(Error::ParticipantNotFound(
				session.participant().resource().to_string(),
			))
		}
	}

	pub fn is_joined<J: Into<Jid>>(&self, _jid: &J) -> bool {
		true
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::component::TestComponent;
	use crate::tests::templates::{
		LOUISE_BARE, LOUISE_FULL1, LOUISE_FULL2, LOUISE_NICK, LOUISE_ROOM1_PART,
		LOUISE_ROOM1_PART2, ROOM1_BARE, ROSA_FULL1, ROSA_NICK, ROSA_ROOM1_PART, SUGAKO_FULL1,
		SUGAKO_NICK, SUGAKO_ROOM1_PART, new_room,
	};
	use std::str::FromStr;
	use tokio_xmpp::{
		Stanza,
		jid::{BareJid, FullJid},
		minidom::Element,
		parsers::{
			muc::{
				MucUser,
				user::{Affiliation, Item as MucItem, Role, Status as MucStatus},
			},
			presence::{Presence, Type as PresenceType},
		},
	};

	#[tokio::test]
	async fn broadcast_presence_resync() {
		let roomjid = BareJid::from_str("room@muc").unwrap();
		let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
		let participant1 = roomjid.clone().with_resource_str("nick1").unwrap();
		let realjid2 = FullJid::from_str("qxx@foo/bar").unwrap();
		let participant2 = roomjid.clone().with_resource_str("nick2").unwrap();
		let realjid3 = FullJid::from_str("bar@qxx/foo").unwrap();
		let participant3 = roomjid.clone().with_resource_str("nick3").unwrap();

		let presence1 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid1.clone())
				.with_to(participant1.clone()),
		)
		.unwrap();

		let presence2 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid2.clone())
				.with_to(participant2.clone()),
		)
		.unwrap();

		let presence3 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid3.clone())
				.with_to(participant3.clone()),
		)
		.unwrap();

		let mut room = Room::new(roomjid.clone());

		room.occupants = BTreeMap::new();
		room.occupants.insert(
			participant1.resource().to_string(),
			Occupant::new(presence1).unwrap(),
		);
		room.occupants.insert(
			participant2.resource().to_string(),
			Occupant::new(presence2).unwrap(),
		);
		let occupant3 = Occupant::new(presence3.clone()).unwrap();
		room.occupants
			.insert(participant3.resource().to_string(), occupant3.clone());

		let self_item = MucItem::try_from(
            r#"<item xmlns="http://jabber.org/protocol/muc#user" affiliation="owner" role="moderator" jid="bar@qxx/foo"/>"#
                .parse::<Element>()
                .unwrap()
            ).unwrap();

		// BroadcastPresence::Resync
		let mut component = TestComponent::new::<Stanza>(vec![]);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant1.clone())
				.with_to(realjid3.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant2.clone())
				.with_to(realjid3.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant3.clone())
				.with_to(realjid3.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
						items: vec![self_item.clone()],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		room.broadcast_presence(
			&mut component,
			&occupant3,
			presence3,
			BroadcastPresence::Resync,
			None,
		)
		.await
		.unwrap();
	}

	#[tokio::test]
	async fn broadcast_presence_update() {
		let roomjid = BareJid::from_str("room@muc").unwrap();
		let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
		let participant1 = roomjid.clone().with_resource_str("nick1").unwrap();
		let realjid2 = FullJid::from_str("qxx@foo/bar").unwrap();
		let participant2 = roomjid.clone().with_resource_str("nick2").unwrap();
		let realjid3 = FullJid::from_str("bar@qxx/foo").unwrap();
		let participant3 = roomjid.clone().with_resource_str("nick3").unwrap();

		let presence1 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid1.clone())
				.with_to(participant1.clone()),
		)
		.unwrap();

		let presence2 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid2.clone())
				.with_to(participant2.clone()),
		)
		.unwrap();

		let presence3 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid3.clone())
				.with_to(participant3.clone()),
		)
		.unwrap();

		let mut room = Room::new(roomjid.clone());

		room.occupants = BTreeMap::new();
		room.occupants.insert(
			participant1.resource().to_string(),
			Occupant::new(presence1).unwrap(),
		);
		room.occupants.insert(
			participant2.resource().to_string(),
			Occupant::new(presence2).unwrap(),
		);
		let occupant3 = Occupant::new(presence3.clone()).unwrap();
		room.occupants
			.insert(participant3.resource().to_string(), occupant3.clone());

		// BroadcastPresence::Update
		let mut component = TestComponent::new::<Stanza>(vec![]);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant3.clone())
				.with_to(realjid1.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant3.clone())
				.with_to(realjid2.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		room.broadcast_presence(
			&mut component,
			&occupant3,
			presence3,
			BroadcastPresence::Update,
			None,
		)
		.await
		.unwrap();
	}

	#[tokio::test]
	async fn broadcast_presence_join() {
		let roomjid = BareJid::from_str("room@muc").unwrap();
		let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
		let participant1 = roomjid.clone().with_resource_str("nick1").unwrap();
		let realjid2 = FullJid::from_str("qxx@foo/bar").unwrap();
		let participant2 = roomjid.clone().with_resource_str("nick2").unwrap();
		let realjid3 = FullJid::from_str("bar@qxx/foo").unwrap();
		let participant3 = roomjid.clone().with_resource_str("nick3").unwrap();

		let presence1 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid1.clone())
				.with_to(participant1.clone()),
		)
		.unwrap();

		let presence2 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid2.clone())
				.with_to(participant2.clone()),
		)
		.unwrap();

		let presence3 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(realjid3.clone())
				.with_to(participant3.clone()),
		)
		.unwrap();

		let mut room = Room::new(roomjid.clone());

		room.occupants = BTreeMap::new();
		room.occupants.insert(
			participant1.resource().to_string(),
			Occupant::new(presence1.clone()).unwrap(),
		);
		room.occupants.insert(
			participant2.resource().to_string(),
			Occupant::new(presence2.clone()).unwrap(),
		);
		let occupant3 = Occupant::new(presence3.clone()).unwrap();
		room.occupants
			.insert(participant3.resource().to_string(), occupant3.clone());

		let self_item = MucItem::try_from(
            r#"<item xmlns="http://jabber.org/protocol/muc#user" affiliation="owner" role="moderator" jid="bar@qxx/foo"/>"#
                .parse::<Element>()
                .unwrap()
            ).unwrap();

		// BroadcastPresence::Join
		let mut component = TestComponent::new::<Stanza>(vec![]);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant1.clone())
				.with_to(realjid3.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant3.clone())
				.with_to(realjid1.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant2.clone())
				.with_to(realjid3.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant3.clone())
				.with_to(realjid2.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::None)
				.with_from(participant3.clone())
				.with_to(realjid3.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
						items: vec![self_item],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		room.broadcast_presence(
			&mut component,
			&occupant3,
			presence3,
			BroadcastPresence::Join,
			None,
		)
		.await
		.unwrap();
	}

	#[tokio::test]
	async fn broadcast_presence_leave() {
		let presence_louise = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(LOUISE_FULL1.clone())
				.with_to(LOUISE_ROOM1_PART.clone()),
		)
		.unwrap();

		let presence_sugako = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(SUGAKO_FULL1.clone())
				.with_to(SUGAKO_ROOM1_PART.clone()),
		)
		.unwrap();

		let presence_rosa = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(ROSA_FULL1.clone())
				.with_to(ROSA_ROOM1_PART.clone()),
		)
		.unwrap();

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
		let mut component = TestComponent::new::<Stanza>(vec![]);

		component.expect(
			Presence::new(PresenceType::Unavailable)
				.with_from(ROSA_ROOM1_PART.clone())
				.with_to(LOUISE_FULL1.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::None)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::Unavailable)
				.with_from(ROSA_ROOM1_PART.clone())
				.with_to(SUGAKO_FULL1.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![],
						items: vec![MucItem::new(Affiliation::Owner, Role::None)],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		component.expect(
			Presence::new(PresenceType::Unavailable)
				.with_from(ROSA_ROOM1_PART.clone())
				.with_to(ROSA_FULL1.clone())
				.with_payloads(vec![
					MucUser {
						status: vec![MucStatus::SelfPresence],
						items: vec![
							MucItem::new(Affiliation::Owner, Role::None)
								.with_jid(ROSA_FULL1.clone()),
						],
						decline: None,
						invite: None,
					}
					.into(),
				]),
		);

		let presence_leave = PresenceFull::try_from(
			Presence::new(PresenceType::Unavailable)
				.with_from(ROSA_FULL1.clone())
				.with_to(ROSA_ROOM1_PART.clone()),
		)
		.unwrap();

		room.broadcast_presence(
			&mut component,
			&occupant3,
			presence_leave,
			BroadcastPresence::Leave,
			None,
		)
		.await
		.unwrap();
	}

	#[tokio::test]
	async fn get_occupant() {
		let room = new_room(
			ROOM1_BARE.clone(),
			vec![
				(LOUISE_NICK, vec![LOUISE_FULL1.clone()]),
				("newnick", vec![LOUISE_FULL2.clone()]),
			],
		)
		.await;

		let result = room.occupants.get("newnick").unwrap();

		let presence1 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(FullJid::from(LOUISE_FULL2.clone()))
				.with_to(FullJid::from(LOUISE_ROOM1_PART2.clone())),
		)
		.unwrap();
		let session1 = Session::try_from(presence1).unwrap();
		match room.get_occupant(&session1) {
			Ok(occupant) => assert_eq!(occupant, result),
			other => panic!("Error: {other:?}"),
		}

		// Sessions not joined to the room, even from the same barejid, should be rejected
		let louise_full3 = LOUISE_BARE.clone().with_resource_str("othernick").unwrap();
		let presence2 = PresenceFull::try_from(
			Presence::new(PresenceType::None)
				.with_from(FullJid::from(louise_full3))
				.with_to(FullJid::from(LOUISE_ROOM1_PART2.clone())),
		)
		.unwrap();
		let session2 = Session::try_from(presence2).unwrap();
		match room.get_occupant(&session2) {
			Err(Error::NonexistantSession) => (),
			other => panic!("Error: {other:?}"),
		}
	}
}
