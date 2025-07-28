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
	LOUISE_FULL1, LOUISE_NICK, LOUISE_NICK2, LOUISE_ROOM1_PART, LOUISE_ROOM1_PART2, PETER_FULL1,
	PETER_NICK, PETER_ROOM1_PART, ROOM1_BARE, ROSA_FULL1, ROSA_ROOM1_PART, SUGAKO_FULL1,
	SUGAKO_NICK, SUGAKO_ROOM1_PART, new_room, two_participant_room,
};

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use jid::{BareJid, Jid};
use tokio_xmpp::{
	Element,
	parsers::{
		delay::Delay,
		message::{Message, MessageType, Subject as MessageSubject},
		muc::{
			Muc, MucUser,
			user::{Affiliation, Item as MucItem, Role, Status as MucStatus},
		},
		presence::{Presence, Show as PresenceShow, Type as PresenceType},
		stanza_error::{DefinedCondition, ErrorType, StanzaError},
	},
};

#[tokio::test]
async fn join_empty_room() {
	// <x xmlns='http://jabber.org/protocol/muc'/>
	let join: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let mut component = TestComponent::new(vec![join]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	// Room is empty so there should be:
	// - No presence sent except for self-presence
	// - No message history
	// - Empty subject.
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
					],
				}
				.into(),
			]),
	);

	component.expect_message(
		Jid::Full(LOUISE_FULL1.clone()),
		move |mut out| {
			let roomjid = ROOM1_BARE.clone();

			let mut subjects = BTreeMap::new();
			subjects.insert(String::from("en"), MessageSubject::from_str("").unwrap());
			let expected: Element = Message {
				// Set by the first participant
				from: Some(Jid::Full(LOUISE_ROOM1_PART.clone())),
				to: Some(Jid::Full(LOUISE_FULL1.clone())),
				id: None,
				type_: MessageType::Groupchat,
				bodies: BTreeMap::new(),
				subjects,
				thread: None,
				payloads: Vec::new(),
			}
			.into();

			assert_eq!(out.payloads.len(), 1);
			let delay = Delay::try_from(out.payloads[0].clone()).unwrap();
			// Ensure delay is issued from the room JID. Ignore stamp as it'll always vary.
			assert_eq!(delay.from, Some(Jid::Bare(roomjid)));

			out.payloads = vec![];
			assert_eq!(
				String::from(&expected),
				String::from(&Into::<Element>::into(out))
			);
		},
		"Room subject to participant1",
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();

	assert_eq!(rooms.len(), 1);
	match rooms.get(&ROOM1_BARE) {
		Some(room) => assert_eq!(room.occupants.len(), 1),
		None => panic!(),
	}
}

#[tokio::test]
async fn join_nick_already_assigned() {
	// <x xmlns='http://jabber.org/protocol/muc'/>
	let join1: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let join2: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(SUGAKO_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone())) // Same participant JID
		.with_payloads(vec![Muc::new().into()])
		.into();

	let mut component = TestComponent::new(vec![join1, join2]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect_presence(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Self-presence for first participant",
	);
	component.expect_message(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Subject for first participant",
	);

	component.expect(
		Presence::new(PresenceType::Error)
			.with_from(LOUISE_ROOM1_PART.clone())
			.with_to(Jid::Full(SUGAKO_FULL1.clone()))
			.with_payloads(vec![
				Muc::new().into(),
				StanzaError::new(
					ErrorType::Cancel,
					DefinedCondition::Conflict,
					"en",
					format!("Nickname conflict: {}", LOUISE_NICK),
				)
				.into(),
			]),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();

	match rooms.get(&ROOM1_BARE) {
		Some(room) => assert_eq!(room.occupants.len(), 1),
		None => panic!(),
	}
}

#[tokio::test]
async fn join_existing_room() {
	let join1: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let join2: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(SUGAKO_FULL1.clone()))
		.with_to(Jid::Full(SUGAKO_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let mut component = TestComponent::new(vec![join1, join2]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect_presence(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Self-presence for participant1",
	);
	component.expect_message(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Subject for participant1",
	);

	// Participant1 presence for participant2
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
			.with_to(Jid::Full(SUGAKO_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: Vec::new(),
					items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
				}
				.into(),
			]),
	);

	// Participant2 presence for participant1
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: Vec::new(),
					items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
				}
				.into(),
			]),
	);

	// self-presence for participant2
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
			.with_to(Jid::Full(SUGAKO_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(SUGAKO_FULL1.clone()),
					],
				}
				.into(),
			]),
	);

	component.expect_message(
		Jid::Full(SUGAKO_FULL1.clone()),
		|el| {
			let mut subjects = BTreeMap::new();
			subjects.insert(String::from("en"), MessageSubject::from_str("").unwrap());
			let expected: Element = Message {
				// Set by the first participant
				from: Some(Jid::Full(LOUISE_ROOM1_PART.clone())),
				to: Some(Jid::Full(SUGAKO_FULL1.clone())),
				id: None,
				type_: MessageType::Groupchat,
				bodies: BTreeMap::new(),
				subjects,
				thread: None,
				payloads: Vec::new(),
			}
			.into();

			let mut out = Message::try_from(el).unwrap();
			// Check that <delay/> is present. Don't check content as it's checked in a test earlier
			assert_eq!(out.payloads.len(), 1);
			let _delay = Delay::try_from(out.payloads[0].clone()).unwrap();

			out.payloads = vec![];
			assert_eq!(
				String::from(&expected),
				String::from(&Into::<Element>::into(out))
			);
		},
		"Subject for participant2",
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();

	match rooms.get(&ROOM1_BARE) {
		Some(room) => assert_eq!(room.occupants.len(), 2),
		None => panic!(),
	}
}

#[tokio::test]
async fn resync() {
	let join1: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let join2: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(SUGAKO_FULL1.clone()))
		.with_to(Jid::Full(SUGAKO_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let mut component = TestComponent::new(vec![join1.clone(), join2, join1]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect_presence(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Self-presence for participant1",
	);
	component.expect_message(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Subject for participant1",
	);
	component.expect_presence(
		Jid::Full(SUGAKO_FULL1.clone()),
		|_| (),
		"Participant1 presence for participant2",
	);
	component.expect_presence(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Participant2 presence for participant1",
	);
	component.expect_presence(
		Jid::Full(SUGAKO_FULL1.clone()),
		|_| (),
		"Self-presence for participant2",
	);
	component.expect_message(
		Jid::Full(SUGAKO_FULL1.clone()),
		|_| (),
		"Subject for participant2",
	);

	// Resync: Participant2 presence for participant1
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: Vec::new(),
					items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
				}
				.into(),
			]),
	);

	// Resync: Participant1 self-presence
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
					],
				}
				.into(),
			]),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();

	match rooms.get(&ROOM1_BARE) {
		Some(room) => assert_eq!(room.occupants.len(), 2),
		None => panic!(),
	}
}

#[tokio::test]
async fn leave_non_existing_room() {
	let leave1: Element = Presence::new(PresenceType::Unavailable)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
		.into();

	// Non-existing room
	let mut component = TestComponent::new(vec![leave1]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();
	handle_stanza(&mut component, &mut rooms).await.unwrap();
	// The leave should be ignored, there should be no output at all.
}

#[tokio::test]
async fn leave_last_participant() {
	let join1: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let leave1: Element = Presence::new(PresenceType::Unavailable)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
		.into();

	// Last occupant
	let mut component = TestComponent::new(vec![join1, leave1]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect_presence(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Self-presence for participant1",
	);
	component.expect_message(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Subject for participant1",
	);

	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::None).with_jid(LOUISE_FULL1.clone()),
					],
				}
				.into(),
			]),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();

	assert_eq!(rooms.len(), 0);
}

#[tokio::test]
async fn leave_room_not_last() {
	let join1: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let join2: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(SUGAKO_FULL1.clone()))
		.with_to(Jid::Full(SUGAKO_ROOM1_PART.clone()))
		.with_payloads(vec![Muc::new().into()])
		.into();

	let leave2: Element = Presence::new(PresenceType::Unavailable)
		.with_from(Jid::Full(SUGAKO_FULL1.clone()))
		.with_to(Jid::Full(SUGAKO_ROOM1_PART.clone()))
		.into();

	// Room still has occupants after leave
	let mut component = TestComponent::new(vec![join1, join2, leave2]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect_presence(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Self-presence for participant1",
	);
	component.expect_message(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Subject message for participant1",
	);
	component.expect_presence(
		Jid::Full(SUGAKO_FULL1.clone()),
		|_| (),
		"Participant1 presence for participant2",
	);
	component.expect_presence(
		Jid::Full(SUGAKO_FULL1.clone()),
		|_| (),
		"Self-presence for participant2",
	);
	component.expect_presence(
		Jid::Full(LOUISE_FULL1.clone()),
		|_| (),
		"Participant2 presence for participant1",
	);
	component.expect_message(
		Jid::Full(SUGAKO_FULL1.clone()),
		|_| (),
		"Subject message for participant2",
	);

	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: Vec::new(),
					items: vec![MucItem::new(Affiliation::Owner, Role::None)],
				}
				.into(),
			]),
	);

	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
			.with_to(Jid::Full(SUGAKO_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::None).with_jid(SUGAKO_FULL1.clone()),
					],
				}
				.into(),
			]),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();
	assert_eq!(rooms.len(), 1);
	match rooms.get(&ROOM1_BARE) {
		Some(room) => assert_eq!(room.occupants.len(), 1),
		None => panic!(),
	}
}

#[tokio::test]
async fn update_joined() {
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();
	rooms.insert(
		ROOM1_BARE.clone(),
		new_room(
			ROOM1_BARE.clone(),
			vec![
				(SUGAKO_NICK, vec![SUGAKO_FULL1.clone()]),
				(PETER_NICK, vec![PETER_FULL1.clone()]),
			],
		)
		.await,
	);

	let update1: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(PETER_FULL1.clone()))
		.with_to(Jid::Full(PETER_ROOM1_PART.clone()))
		.with_show(PresenceShow::Away)
		.into();

	let mut component = TestComponent::new(vec![update1]);

	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(PETER_ROOM1_PART.clone()))
			.with_to(Jid::Full(SUGAKO_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: Vec::new(),
					items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
				}
				.into(),
			])
			.with_show(PresenceShow::Away),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn update_not_joined() {
	// https://xmpp.org/extensions/xep-0045.html#example-43
	// GC1 join presence

	let update: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(ROSA_FULL1.clone()))
		.with_to(Jid::Full(ROSA_ROOM1_PART.clone()))
		.into();

	let mut component = TestComponent::new(vec![update]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();
	rooms.insert(ROOM1_BARE.clone(), two_participant_room(ROOM1_BARE.clone()));

	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(Jid::Full(ROSA_ROOM1_PART.clone()))
			.with_to(Jid::Full(ROSA_FULL1.clone()))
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
				}
				.into(),
			]),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn nickname_change() {
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();
	rooms.insert(
		ROOM1_BARE.clone(),
		new_room(
			ROOM1_BARE.clone(),
			vec![
				(LOUISE_NICK, vec![LOUISE_FULL1.clone()]),
				(SUGAKO_NICK, vec![SUGAKO_FULL1.clone()]),
			],
		)
		.await,
	);

	let update: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(LOUISE_ROOM1_PART2.clone()))
		.into();

	let mut component = TestComponent::new(vec![update]);

	// Unavailable to self
	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence, MucStatus::NewNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::None)
							.with_nick(LOUISE_NICK2)
							.with_jid(LOUISE_FULL1.clone()),
					],
				}
				.into(),
			]),
	);

	// Available to self
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(LOUISE_ROOM1_PART2.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::SelfPresence],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::Moderator)
							.with_jid(LOUISE_FULL1.clone()),
					],
				}
				.into(),
			]),
	);

	// Unavailable to Sugako
	component.expect(
		Presence::new(PresenceType::Unavailable)
			.with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
			.with_to(Jid::Full(SUGAKO_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![MucStatus::NewNick],
					items: vec![
						MucItem::new(Affiliation::Owner, Role::None).with_nick(LOUISE_NICK2),
					],
				}
				.into(),
			]),
	);

	// Available to Sugako
	component.expect(
		Presence::new(PresenceType::None)
			.with_from(Jid::Full(LOUISE_ROOM1_PART2.clone()))
			.with_to(Jid::Full(SUGAKO_FULL1.clone()))
			.with_payloads(vec![
				MucUser {
					status: vec![],
					items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
				}
				.into(),
			]),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn nickname_conflict() {
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();
	rooms.insert(
		ROOM1_BARE.clone(),
		new_room(
			ROOM1_BARE.clone(),
			vec![
				(LOUISE_NICK, vec![LOUISE_FULL1.clone()]),
				(SUGAKO_NICK, vec![SUGAKO_FULL1.clone()]),
			],
		)
		.await,
	);

	let update: Element = Presence::new(PresenceType::None)
		.with_from(Jid::Full(LOUISE_FULL1.clone()))
		.with_to(Jid::Full(SUGAKO_ROOM1_PART.clone()))
		.into();

	let mut component = TestComponent::new(vec![update]);

	// Conflict presence
	component.expect(
		Presence::new(PresenceType::Error)
			.with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
			.with_to(Jid::Full(LOUISE_FULL1.clone()))
			.with_payloads(vec![
				Muc::new().into(),
				StanzaError::new(
					ErrorType::Cancel,
					DefinedCondition::Conflict,
					"en",
					format!("Nickname conflict: {}", SUGAKO_NICK),
				)
				.into(),
			]),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();
}
