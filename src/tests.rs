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

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use lazy_static::lazy_static;
use xmpp_parsers::{
    delay::Delay,
    iq::{Iq, IqType},
    message::{Message, MessageType, Subject as MessageSubject},
    muc::{
        user::{Affiliation, Item as MucItem, Role, Status as MucStatus},
        Muc, MucUser,
    },
    presence::{Presence, Type as PresenceType},
    stanza_error::{DefinedCondition, ErrorType, StanzaError},
    BareJid, Element, FullJid, Jid,
};

lazy_static! {
    static ref COMPONENT_JID: BareJid = BareJid::from_str("muc.component").unwrap();
}

#[tokio::test]
async fn test_iq_unimplemented() {
    let from = Jid::Full(FullJid::from_str("foo@bar/qxx").unwrap());
    let to = Jid::Bare(COMPONENT_JID.clone());

    let disco: Element = Iq {
        from: Some(from.clone()),
        to: Some(to.clone()),
        id: String::from("disco"),
        payload: IqType::Get(Element::builder("x", "urn:example:unimplemented").build()),
    }
    .into();

    let reply: Element = Iq::from_error(
        "disco",
        StanzaError::new(
            ErrorType::Cancel,
            DefinedCondition::ServiceUnavailable,
            "en",
            "No handler defined for this kind of iq.",
        ),
    )
    .with_from(to)
    .with_to(from)
    .into();

    let mut component = TestComponent::new(vec![disco]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect(reply);
    handle_stanza(&mut component, &mut rooms).await.unwrap();
    component.assert();
}

#[tokio::test]
async fn test_join_presence_empty_room() {
    let from = FullJid::from_str("foo@bar/qxx").unwrap();
    let to = COMPONENT_JID
        .clone()
        .with_node("room")
        .with_resource("nick");
    let roomjid = COMPONENT_JID.clone().with_node("room");

    // <x xmlns='http://jabber.org/protocol/muc'/>
    let join: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(from.clone()))
        .with_to(Jid::Full(to.clone()))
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
            .with_from(Jid::Full(to.clone()))
            .with_to(Jid::Full(from.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item.jid = Some(from.clone());
                    item
                }],
            }
            .into()]),
    );

    component.expect_message(move |mut out| {
        let roomjid = COMPONENT_JID.clone().with_node("room");

        let mut subjects = BTreeMap::new();
        subjects.insert(String::from("en"), MessageSubject::from_str("").unwrap());
        let expected: Element = Message {
            // Set by the first participant
            from: Some(Jid::Full(to)),
            to: Some(Jid::Full(from)),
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
    }, "Room subject to participant1");

    handle_stanza(&mut component, &mut rooms).await.unwrap();
    component.assert();

    assert_eq!(rooms.len(), 1);
    match rooms.get(&roomjid) {
        Some(room) => assert_eq!(room.occupants.len(), 1),
        None => panic!(),
    }
}

#[tokio::test]
async fn test_join_presence_nick_already_assigned() {
    let nick = "nick";

    let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
    let realjid2 = FullJid::from_str("qxx@bar/foo").unwrap();
    let participant = COMPONENT_JID
        .clone()
        .with_node("room")
        .with_resource(nick.clone());
    let roomjid = COMPONENT_JID.clone().with_node("room");

    // <x xmlns='http://jabber.org/protocol/muc'/>
    let join1: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid1.clone()))
        .with_to(Jid::Full(participant.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let join2: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid2.clone()))
        .with_to(Jid::Full(participant.clone())) // Same participant JID
        .with_payloads(vec![Muc::new().into()])
        .into();

    let mut component = TestComponent::new(vec![join1, join2]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect_presence(|_| (), "Self-presence for first participant");
    component.expect_message(|_| (), "Subject for first participant");

    component.expect(
        Presence::new(PresenceType::Error)
            .with_from(participant)
            .with_to(realjid2)
            .with_payloads(vec![StanzaError::new(
                ErrorType::Cancel,
                DefinedCondition::Conflict,
                "en",
                format!("Nickname conflict: {}", nick),
            )
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();
    component.assert();

    match rooms.get(&roomjid) {
        Some(room) => assert_eq!(room.occupants.len(), 1),
        None => panic!(),
    }
}

#[tokio::test]
async fn test_join_presence_existing_room() {
    let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
    let realjid2 = FullJid::from_str("qxx@bar/foo").unwrap();
    let roomjid = COMPONENT_JID.clone().with_node("room");
    let participant1 = roomjid.clone().with_resource("nick1");
    let participant2 = roomjid.clone().with_resource("nick2");

    let join1: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid1.clone()))
        .with_to(Jid::Full(participant1.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let join2: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid2.clone()))
        .with_to(Jid::Full(participant2.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let mut component = TestComponent::new(vec![join1, join2]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect_presence(|_| (), "Self-presence for participant1");
    component.expect_message(|_| (), "Subject for participant1");

    // Participant1 presence for participant2
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(participant1.clone()))
            .with_to(Jid::Full(realjid2.clone()))
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
            }
            .into()]),
    );

    // Participant2 presence for participant1
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(participant2.clone()))
            .with_to(Jid::Full(realjid1.clone()))
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
            }
            .into()]),
    );

    // self-presence for participant2
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(participant2))
            .with_to(Jid::Full(realjid2.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item.jid = Some(realjid2.clone());
                    item
                }],
            }
            .into()]),
    );

    component.expect_message(|el| {
        let mut subjects = BTreeMap::new();
        subjects.insert(String::from("en"), MessageSubject::from_str("").unwrap());
        let expected: Element = Message {
            // Set by the first participant
            from: Some(Jid::Full(participant1)),
            to: Some(Jid::Full(realjid2)),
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
    }, "Subject for participant2");

    handle_stanza(&mut component, &mut rooms).await.unwrap();
    component.assert();

    match rooms.get(&roomjid) {
        Some(room) => assert_eq!(room.occupants.len(), 2),
        None => panic!(),
    }
}

#[tokio::test]
async fn test_presence_resync() {
    let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
    let realjid2 = FullJid::from_str("qxx@bar/foo").unwrap();
    let roomjid = COMPONENT_JID.clone().with_node("room");
    let participant1 = roomjid.clone().with_resource("nick1");
    let participant2 = roomjid.clone().with_resource("nick2");

    let join1: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid1.clone()))
        .with_to(Jid::Full(participant1.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let join2: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid2.clone()))
        .with_to(Jid::Full(participant2.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let mut component = TestComponent::new(vec![join1.clone(), join2, join1]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect_presence(|_| (), "Self-presence for participant1");
    component.expect_message(|_| (), "Subject for participant1");
    component.expect_presence(|_| (), "Participant1 presence for participant2");
    component.expect_presence(|_| (), "Participant2 presence for participant1");
    component.expect_presence(|_| (), "Self-presence for participant2");
    component.expect_message(|_| (), "Subject for participant2");

    // Resync: Participant2 presence for participant1
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(participant2.clone()))
            .with_to(Jid::Full(realjid1.clone()))
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::Moderator)],
            }
            .into()]),
    );

    // Resync: Participant1 self-presence
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(participant1))
            .with_to(Jid::Full(realjid1.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item.jid = Some(realjid1.clone());
                    item
                }],
            }
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();
    component.assert();

    match rooms.get(&roomjid) {
        Some(room) => assert_eq!(room.occupants.len(), 2),
        None => panic!(),
    }
}

#[tokio::test]
async fn test_leave_non_existing_room() {
    let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
    let roomjid = COMPONENT_JID.clone().with_node("room");
    let participant1 = roomjid.clone().with_resource("nick1");

    let leave1: Element = Presence::new(PresenceType::Unavailable)
        .with_from(Jid::Full(realjid1.clone()))
        .with_to(Jid::Full(participant1.clone()))
        .into();

    // Non-existing room
    let mut component = TestComponent::new(vec![leave1]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();
    handle_stanza(&mut component, &mut rooms).await.unwrap();
    // The leave should be ignored, there should be no output at all.
    component.assert();
}

#[tokio::test]
async fn test_leave_last_participant() {
    let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
    let roomjid = COMPONENT_JID.clone().with_node("room");
    let participant1 = roomjid.clone().with_resource("nick1");

    let join1: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid1.clone()))
        .with_to(Jid::Full(participant1.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let leave1: Element = Presence::new(PresenceType::Unavailable)
        .with_from(Jid::Full(realjid1.clone()))
        .with_to(Jid::Full(participant1.clone()))
        .into();

    // Last occupant
    let mut component = TestComponent::new(vec![join1, leave1]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect_presence(|_| (), "Self-presence for participant1");
    component.expect_message(|_| (), "Subject for participant1");

    component.expect(
        Presence::new(PresenceType::Unavailable)
            .with_from(Jid::Full(participant1.clone()))
            .with_to(Jid::Full(realjid1.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence],
                items: vec![MucItem::new(Affiliation::Owner, Role::None)],
            }
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();

    component.assert();
    assert_eq!(rooms.len(), 0);
}

#[tokio::test]
async fn test_leave_room_not_last() {
    let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
    let realjid2 = FullJid::from_str("qxx@bar/foo").unwrap();
    let roomjid = COMPONENT_JID.clone().with_node("room");
    let participant1 = roomjid.clone().with_resource("nick1");
    let participant2 = roomjid.clone().with_resource("nick2");

    let join1: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid1.clone()))
        .with_to(Jid::Full(participant1.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let join2: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid2.clone()))
        .with_to(Jid::Full(participant2.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let leave2: Element = Presence::new(PresenceType::Unavailable)
        .with_from(Jid::Full(realjid2.clone()))
        .with_to(Jid::Full(participant2.clone()))
        .into();

    // Room still has occupants after leave
    let mut component = TestComponent::new(vec![join1, join2, leave2]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect_presence(|_| (), "Self-presence for participant1");
    component.expect_message(|_| (), "Subject message for participant1");
    component.expect_presence(|_| (), "Participant1 presence for participant2");
    component.expect_presence(|_| (), "Self-presence for participant2");
    component.expect_presence(|_| (), "Participant2 presence for participant1");
    component.expect_message(|_| (), "Subject message for participant2");

    component.expect(
        Presence::new(PresenceType::Unavailable)
            .with_from(Jid::Full(participant2.clone()))
            .with_to(Jid::Full(realjid1.clone()))
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: vec![MucItem::new(Affiliation::Owner, Role::None)],
            }
            .into()]),
    );

    component.expect(
        Presence::new(PresenceType::Unavailable)
            .with_from(Jid::Full(participant2.clone()))
            .with_to(Jid::Full(realjid2.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence],
                items: vec![MucItem::new(Affiliation::Owner, Role::None)],
            }
            .into()]),
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();
    component.assert();
    assert_eq!(rooms.len(), 1);
    match rooms.get(&roomjid) {
        Some(room) => assert_eq!(room.occupants.len(), 1),
        None => panic!(),
    }
}

#[tokio::test]
async fn test_join_msn() {
    let barejid = BareJid::from_str("foo@bar").unwrap();
    let realjid1 = barejid.clone().with_resource("qxx");
    let realjid2 = barejid.clone().with_resource("hah");
    let roomjid = COMPONENT_JID.clone().with_node("room");
    let participant1 = roomjid.clone().with_resource("nick1");

    let join1: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid1.clone()))
        .with_to(Jid::Full(participant1.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let join2: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(realjid2.clone()))
        .with_to(Jid::Full(participant1.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let mut component = TestComponent::new(vec![join1, join2]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(participant1.clone()))
            .with_to(Jid::Full(realjid1.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: vec![{
                    let mut item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    item.jid = Some(realjid1.clone());
                    item
                }],
            }
            .into()]),
    );

    component.expect_message(|_| (), "Subject message for participant1");

    // New session joins
    // Participant1 presence for participant2
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(participant1.clone()))
            .with_to(Jid::Full(realjid1.clone()))
            .with_payloads(vec![MucUser {
                status: Vec::new(),
                items: {
                    let item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    let mut item1 = item.clone();
                    item1.jid = Some(realjid1.clone());
                    let mut item2 = item.clone();
                    item2.jid = Some(realjid2.clone());
                    vec![item1, item2]
                },
            }
            .into()]),
    );

    // Self-presence for participant2
    component.expect(
        Presence::new(PresenceType::None)
            .with_from(Jid::Full(participant1.clone()))
            .with_to(Jid::Full(realjid2.clone()))
            .with_payloads(vec![MucUser {
                status: vec![MucStatus::SelfPresence, MucStatus::AssignedNick],
                items: {
                    let item = MucItem::new(Affiliation::Owner, Role::Moderator);
                    let mut item1 = item.clone();
                    item1.jid = Some(realjid1.clone());
                    let mut item2 = item.clone();
                    item2.jid = Some(realjid2.clone());
                    vec![item1, item2]
                },
            }
            .into()]),
    );

    component.expect_message(|_| (), "Subject message for participant2");

    handle_stanza(&mut component, &mut rooms).await.unwrap();
    component.assert();

    assert_eq!(rooms.len(), 1);
    match rooms.get(&roomjid) {
        Some(room) => {
            assert_eq!(room.occupants.len(), 1);
            assert_eq!(
                room.occupants
                    .get(&participant1.resource)
                    .unwrap()
                    .sessions
                    .len(),
                2
            );
        }
        None => panic!(),
    }
}
