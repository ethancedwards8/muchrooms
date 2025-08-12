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
use crate::presence::PresenceFull;
use crate::room::Room;
use crate::session::Session;

use std::collections::HashMap;
use std::ops::ControlFlow;

use log::debug;
use tokio_xmpp::parsers::{
	jid::{BareJid, FullJid},
	muc::{
		Muc, MucUser,
		user::{Affiliation, Item as MucItem, Role, Status as MucStatus},
	},
	presence::{Presence, Type as PresenceType},
	stanza_error::{DefinedCondition, ErrorType, StanzaError},
};

pub async fn handle_presence<C: ComponentTrait>(
	component: &mut C,
	presence: Presence,
	rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
	if let Ok(presence) = PresenceFull::try_from(presence.clone()) {
		match presence.type_ {
			PresenceType::None => {
				match handle_presence_full_available(component, presence.clone(), rooms).await {
					Ok(()) => (),
					Err(Error::NickAlreadyAssigned(nick)) => {
						let realjid = presence.from.clone().unwrap();
						let participant = presence.to.clone().unwrap();
						let error = Presence::new(PresenceType::Error)
							.with_from(participant)
							.with_to(realjid)
							.with_payloads(vec![
								Muc::new().into(),
								StanzaError::new(
									ErrorType::Cancel,
									DefinedCondition::Conflict,
									"en",
									format!("Nickname conflict: {nick}"),
								)
								.into(),
							]);
						component.send_stanza(error).await?;
					}
					Err(_) => todo!(),
				}
			}
			PresenceType::Unavailable => {
				handle_presence_full_unavailable(component, presence.clone(), rooms).await?
			}
			_ => debug!("Unhandled Presence Type: {:?}", presence),
		}
	} else {
		debug!("Unhandled Presence: {:?}", presence)
	}

	Ok(())
}

async fn handle_presence_full_available<C: ComponentTrait>(
	component: &mut C,
	presence: PresenceFull,
	rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
	let realjid: FullJid = presence
		.from
		.clone()
		.map(FullJid::try_from)
		.unwrap()
		.unwrap();
	let participant: FullJid = presence.to.clone().map(FullJid::try_from).unwrap().unwrap();
	let roomjid: BareJid = BareJid::from(participant.to_bare());

	let muc = presence
		.payloads
		.clone()
		.into_iter()
		.try_for_each(|payload| match Muc::try_from(payload) {
			Ok(muc) => ControlFlow::Break(muc),
			_ => ControlFlow::Continue(()),
		});

	// TODO: check for features in the Muc element.

	// Room already exists
	if let Some(room) = rooms.get_mut(&roomjid) {
		debug!("Presence received to existing room: {}", &roomjid);
		if let ControlFlow::Break(_) = muc {
			// <{muc}x/> was found
			room.add_session(component, presence.clone()).await?;
		} else if let ControlFlow::Continue(_) = muc {
			// <{muc}x/> wasn't found

			let new_session = Session::try_from(presence.clone())?;

			// Is the session realjid joined?
			if let Ok(joined_session) = room.find_session(&new_session) {
				// Is the session participant the same as the existing session?
				if joined_session.participant() == new_session.participant() {
					room.update_presence(component, presence).await?
				} else {
					room.change_nickname(component, joined_session, new_session)
						.await?;
				}
			} else {
				// Session isn't joined. Reject
				let error = Presence::new(PresenceType::Unavailable)
					.with_from(participant)
					.with_to(realjid)
					.with_payloads(vec![
						MucUser {
							status: vec![
								MucStatus::SelfPresence,
								MucStatus::Kicked,
								MucStatus::ServiceErrorKick,
							],
							items: {
								vec![
									MucItem::new(Affiliation::None, Role::None)
										.with_reason("You are not in the room."),
								]
							},
							decline: None,
							invite: None,
						}
						.into(),
					]);
				component.send_stanza(error).await?
			}

			/*
			match room.update_presence(component, presence.clone()).await {
				Ok(()) => (),
				Err(Error::ParticipantNotFound(_)) => {
				}
				err => err?,
			}
			*/
		}
	} else {
		debug!("Presence received to new room: {}", &roomjid);
		let mut room = Room::new(roomjid.clone());
		room.add_session(component, presence.clone()).await.unwrap();
		let _ = rooms.insert(roomjid, room);
	}

	Ok(())
}

async fn handle_presence_full_unavailable<C: ComponentTrait>(
	component: &mut C,
	presence: PresenceFull,
	rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
	let realjid: FullJid = presence
		.from
		.clone()
		.map(FullJid::try_from)
		.unwrap()
		.unwrap();
	let participant: FullJid = presence.to.clone().map(FullJid::try_from).unwrap().unwrap();
	let roomjid: BareJid = BareJid::from(participant.to_bare());

	let error = Presence::new(PresenceType::Error)
		.with_from(participant.clone())
		.with_to(realjid.clone())
		.with_payloads(vec![
			StanzaError::new(
				ErrorType::Cancel,
				DefinedCondition::ServiceUnavailable,
				"en",
				"Occupant does not exist",
			)
			.into(),
		]);
	if let Some(mut room) = rooms.remove(&roomjid) {
		match room.remove_session(component, presence.clone()).await {
			Ok(()) => (),
			Err(Error::NonexistantSession) => {
				component.send_stanza(error).await.unwrap();
			}
			Err(err) => Err(err).unwrap(),
		}

		// Add the room back
		if !room.occupants.is_empty() {
			rooms.insert(roomjid, room);
		}
	}

	Ok(())
}
