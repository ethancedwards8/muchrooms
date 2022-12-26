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
    new_room, two_participant_room, LOUISE_FULL1, LOUISE_FULL2, LOUISE_NICK, LOUISE_ROOM1_PART,
    PETER_FULL1, PETER_NICK, PETER_ROOM1_PART, ROOM1_BARE, ROSA_FULL1, ROSA_ROOM1_PART,
    SUGAKO_FULL1, SUGAKO_NICK, SUGAKO_ROOM1_PART,
};

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use xmpp_parsers::{
    delay::Delay,
    message::{Message, MessageType, Subject as MessageSubject},
    muc::{
        user::{Affiliation, Item as MucItem, Reason, Role, Status as MucStatus},
        Muc, MucUser,
    },
    presence::{Presence, Show as PresenceShow, Type as PresenceType},
    stanza_error::{DefinedCondition, ErrorType, StanzaError},
    BareJid, Element, Jid,
};

#[tokio::test]
async fn test_join_presence_empty_room() {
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
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item.jid = Some(LOUISE_FULL1.clone());
                    item
                }],
            }
            .into()]),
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
async fn test_join_presence_nick_already_assigned() {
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
            .with_payloads(vec![StanzaError::new(
                ErrorType::Cancel,
                DefinedCondition::Conflict,
                "en",
                format!("Nickname conflict: {}", LOUISE_NICK),
            )
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();

    match rooms.get(&ROOM1_BARE) {
        Some(room) => assert_eq!(room.occupants.len(), 1),
        None => panic!(),
    }
}

#[tokio::test]
async fn test_join_presence_existing_room() {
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
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
            }
            .into()]),
    );

    // Participant2 presence for participant1
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
            .with_to(Jid::Full(LOUISE_FULL1.clone()))
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
            }
            .into()]),
    );

    // self-presence for participant2
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
            .with_to(Jid::Full(SUGAKO_FULL1.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item.jid = Some(SUGAKO_FULL1.clone());
                    item
                }],
            }
            .into()]),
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
async fn test_presence_resync() {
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
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
            }
            .into()]),
    );

    // Resync: Participant1 self-presence
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
            .with_to(Jid::Full(LOUISE_FULL1.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item.jid = Some(LOUISE_FULL1.clone());
                    item
                }],
            }
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();

    match rooms.get(&ROOM1_BARE) {
        Some(room) => assert_eq!(room.occupants.len(), 2),
        None => panic!(),
    }
}

#[tokio::test]
async fn test_leave_non_existing_room() {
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
async fn test_leave_last_participant() {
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
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::None);
                    item.jid = Some(LOUISE_FULL1.clone());
                    item
                }],
            }
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();

    assert_eq!(rooms.len(), 0);
}

#[tokio::test]
async fn test_leave_room_not_last() {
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
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::None)],
            }
            .into()]),
    );

    component.expect(
        Presence::new(PresenceType::Unavailable)
            .with_from(Jid::Full(SUGAKO_ROOM1_PART.clone()))
            .with_to(Jid::Full(SUGAKO_FULL1.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::None);
                    item.jid = Some(SUGAKO_FULL1.clone());
                    item
                }],
            }
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();
    assert_eq!(rooms.len(), 1);
    match rooms.get(&ROOM1_BARE) {
        Some(room) => assert_eq!(room.occupants.len(), 1),
        None => panic!(),
    }
}

#[tokio::test]
async fn test_join_msn() {
    let join1: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(LOUISE_FULL1.clone()))
        .with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let join2: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(LOUISE_FULL2.clone()))
        .with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let mut component = TestComponent::new(vec![join1, join2]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
            .with_to(Jid::Full(LOUISE_FULL1.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item.jid = Some(LOUISE_FULL1.clone());
                    item
                }],
            }
            .into()]),
    );

    component.expect_message(
        Jid::Full(LOUISE_FULL1.clone()),
        |_| (),
        "Subject message for session1",
    );

    // New session joins
    // Participant1 presence for session2
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
            .with_to(Jid::Full(LOUISE_FULL1.clone()))
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: {
                    let item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    let mut item1 = item.clone();
                    item1.jid = Some(LOUISE_FULL1.clone());
                    let mut item2 = item.clone();
                    item2.jid = Some(LOUISE_FULL2.clone());
                    vec![item1, item2]
                },
            }
            .into()]),
    );

    // Self-presence for session2
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
            .with_to(Jid::Full(LOUISE_FULL2.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: {
                    let item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    let mut item1 = item.clone();
                    item1.jid = Some(LOUISE_FULL1.clone());
                    let mut item2 = item.clone();
                    item2.jid = Some(LOUISE_FULL2.clone());
                    vec![item1, item2]
                },
            }
            .into()]),
    );

    component.expect_message(
        Jid::Full(LOUISE_FULL2.clone()),
        |_| (),
        "Subject message for session2",
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();

    assert_eq!(rooms.len(), 1);
    match rooms.get(&ROOM1_BARE) {
        Some(room) => {
            assert_eq!(room.occupants.len(), 1);
            assert_eq!(
                room.occupants
                    .get(&LOUISE_ROOM1_PART.resource)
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
async fn test_presence_update_joined() {
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();
    rooms.insert(
        ROOM1_BARE.clone(),
        new_room(
            ROOM1_BARE.clone(),
            vec![
                (SUGAKO_FULL1.clone(), SUGAKO_NICK),
                (PETER_FULL1.clone(), PETER_NICK),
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
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
            }
            .into()])
            .with_show(PresenceShow::Away),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn test_presence_update_not_joined() {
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
            .with_payloads(vec![MucUser {
                status: vec![
                    MucStatus::SelfPresence,
                    MucStatus::Kicked,
                    MucStatus::ServiceErrorKick,
                ],
                items: {
                    let mut item = MucItem::new(Affiliation::None, Role::None);
                    item.reason = Some(Reason(String::from("You are not in the room.")));
                    vec![item]
                },
            }
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn test_presence_leave_msn() {
    // Ensure the occupant is still valid even though a first session left

    let leave: Element = Presence::new(PresenceType::Unavailable)
        .with_from(Jid::Full(LOUISE_FULL2.clone())) // Not the first session
        .with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
        .into();

    let mut component = TestComponent::new(vec![leave]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();
    rooms.insert(
        ROOM1_BARE.clone(),
        new_room(
            ROOM1_BARE.clone(),
            vec![
                (LOUISE_FULL1.clone(), LOUISE_NICK),
                (SUGAKO_FULL1.clone(), SUGAKO_NICK),
                (LOUISE_FULL2.clone(), LOUISE_NICK),
            ],
        )
        .await,
    );

    // 110 to the leaving session
    component.expect(
        Presence::new(PresenceType::Unavailable)
            .with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
            .with_to(Jid::Full(LOUISE_FULL2.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence],
                items: {
                    let mut item1 = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item1.jid = Some(LOUISE_FULL1.clone());
                    let mut item2 = MucItem::new(Affiliation::Owner, Role::None);
                    item2.jid = Some(LOUISE_FULL2.clone());
                    vec![item1, item2]
                },
            }
            .into()]),
    );

    // Unavailable presence to the other MSN session with @jid of the leaving session
    component.expect(
        Presence::new(PresenceType::Unavailable)
            .with_from(Jid::Full(LOUISE_ROOM1_PART.clone()))
            .with_to(Jid::Full(LOUISE_FULL1.clone()))
            .with_payloads(vec![MucUser {
                status: vec![],
                items: {
                    let mut item1 = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item1.jid = Some(LOUISE_FULL1.clone());
                    let mut item2 = MucItem::new(Affiliation::Owner, Role::None);
                    item2.jid = Some(LOUISE_FULL2.clone());
                    vec![item1, item2]
                },
            }
            .into()]),
    );

    // Presence update to other participants is not necessary as the main session (LOUISE_FULL1) is
    // still alive

    handle_stanza(&mut component, &mut rooms).await.unwrap();

    let occupants = &rooms.get(&ROOM1_BARE).unwrap().occupants;
    let louise = occupants.get(LOUISE_NICK);
    assert!(louise.is_some());
    assert_eq!(louise.unwrap().sessions.len(), 1);
}
