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

use crate::component::TestComponent;
use crate::handlers::handle_stanza;
use crate::room::Room;
use crate::tests::templates::{
	LOUISE_FULL1, LOUISE_FULL2, LOUISE_NICK, LOUISE_NICK2, LOUISE_ROOM1_PART, LOUISE_ROOM1_PART2,
	ROOM1_BARE, SUGAKO_FULL1, SUGAKO_NICK, new_room,
};

use std::collections::HashMap;

use tokio_xmpp::{
	jid::BareJid,
	parsers::{
		muc::{
			Muc, MucUser,
			user::{Affiliation, Item as MucItem, Role, Status as MucStatus},
		},
		presence::{Presence, Type as PresenceType},
	},
};

#[tokio::test]
async fn join() {
	let join1 = Presence::new(PresenceType::None)
		.with_from(LOUISE_FULL1.clone())
		.with_to(LOUISE_ROOM1_PART.clone())
		.with_payloads(vec![Muc::new().into()]);

	let join2 = Presence::new(PresenceType::None)
		.with_from(LOUISE_FULL2.clone())
		.with_to(LOUISE_ROOM1_PART.clone())
		.with_payloads(vec![Muc::new().into()]);

	let mut component = TestComponent::new(vec![join1, join2]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect(
		Presence::new(PresenceType::None)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(LOUISE_FULL1.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	component.expect_message(
		LOUISE_FULL1.clone().into(),
		|_| (),
		"Subject message for session1",
	);

	// New session joins
	// Participant1 presence for session2
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(LOUISE_FULL1.clone())
			.with_payloads(vec![
				MucUser {
					status: Vec::new(),
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL2.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	// Self-presence for session2
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(LOUISE_FULL2.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL2.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	component.expect_message(
		LOUISE_FULL2.clone().into(),
		|_| (),
		"Subject message for session2",
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();

	assert_eq!(rooms.len(), 1);
	match rooms.get(&*ROOM1_BARE) {
		Some(room) => {
			assert_eq!(room.occupants.len(), 1);
			assert_eq!(
				room.occupants
					.get(LOUISE_ROOM1_PART.resource().as_str())
					.unwrap()
					.sessions
					.len(),
				2
			);
		}
		None => panic!(),
	}
}

#[tokio::test]
async fn leave() {
	// Ensure the occupant is still valid even though a first session left

	let leave = Presence::new(PresenceType::Unavailable)
		.with_from(LOUISE_FULL2.clone()) // Not the first session
		.with_to(LOUISE_ROOM1_PART.clone());

	let mut component = TestComponent::new(vec![leave]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();
	rooms.insert(
		ROOM1_BARE.clone(),
		new_room(
			ROOM1_BARE.clone(),
			vec![
				(
					LOUISE_NICK,
					vec![LOUISE_FULL1.clone(), LOUISE_FULL2.clone()],
				),
				(SUGAKO_NICK, vec![SUGAKO_FULL1.clone()]),
			],
		)
		.await,
	);

	// 110 to the leaving session
	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(LOUISE_FULL2.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
						MucItem::new(Affiliation::Owner, Role::None).with_jid(LOUISE_FULL2.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	// Unavailable presence to the other MSN session with @jid of the leaving session
	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(LOUISE_FULL1.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
						MucItem::new(Affiliation::Owner, Role::None).with_jid(LOUISE_FULL2.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	// Presence update to other participants is not necessary as the main session (LOUISE_FULL1) is
	// still alive

	handle_stanza(&mut component, &mut rooms).await.unwrap();

	let occupants = &rooms.get(&*ROOM1_BARE).unwrap().occupants;
	let louise = occupants.get(LOUISE_NICK);
	assert!(louise.is_some());
	assert_eq!(louise.unwrap().sessions.len(), 1);
}

#[tokio::test]
async fn nickname_change_merge() {
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();
	rooms.insert(
		ROOM1_BARE.clone(),
		new_room(
			ROOM1_BARE.clone(),
			vec![
				(LOUISE_NICK, vec![LOUISE_FULL1.clone()]),
				(LOUISE_NICK2, vec![LOUISE_FULL2.clone()]),
				(SUGAKO_NICK, vec![SUGAKO_FULL1.clone()]),
			],
		)
		.await,
	);

	// LOUISE_NICK2 merging with LOUISE_NICK
	let update = Presence::new(PresenceType::None)
		.with_from(LOUISE_FULL2.clone())
		.with_to(LOUISE_ROOM1_PART.clone());

	let mut component = TestComponent::new(vec![update]);

	// Unavailable to self
	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(LOUISE_ROOM1_PART2.clone())
			.with_to(LOUISE_FULL2.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence, MucStatus::NewNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::None)
							.with_nick(LOUISE_NICK)
							.with_jid(LOUISE_FULL2.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	// Available to self
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(LOUISE_FULL2.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL2.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	// Unavailable to other MSN session
	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(LOUISE_ROOM1_PART2.clone())
			.with_to(LOUISE_FULL1.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::NewNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::None)
							.with_nick(LOUISE_NICK)
							.with_jid(LOUISE_FULL2.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	// Available to other MSN session
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(LOUISE_FULL1.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL2.clone()),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	// Unavailable to Sugako
	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(LOUISE_ROOM1_PART2.clone())
			.with_to(SUGAKO_FULL1.clone())
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::NewNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::None).with_nick(LOUISE_NICK),
					],
					decline: None,
					invite: None,
				}
				.into(),
			]),
	);

	// Available to Sugako
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(SUGAKO_FULL1.clone())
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

	handle_stanza(&mut component, &mut rooms).await.unwrap();
}
