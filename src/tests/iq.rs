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
use crate::tests::templates::{COMPONENT_JID, LOUISE_FULL1, LOUISE_ROOM1_PART};

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use xmpp_parsers::{
    disco::{DiscoInfoQuery, DiscoInfoResult, Feature},
    iq::{Iq, IqType},
    muc::Muc,
    ping::Ping,
    presence::{Presence, Type as PresenceType},
    stanza_error::{DefinedCondition, ErrorType, StanzaError},
    BareJid, Element, FullJid, Jid,
};

#[tokio::test]
async fn test_iq_unimplemented() {
    let disco: Element = Iq {
        from: Some(Jid::Full(LOUISE_FULL1.clone())),
        to: Some(Jid::Bare(COMPONENT_JID.clone())),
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
    .with_from(Jid::Bare(COMPONENT_JID.clone()))
    .with_to(Jid::Full(LOUISE_FULL1.clone()))
    .into();

    let mut component = TestComponent::new(vec![disco]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect(reply);
    handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn test_self_ping_answer() {
    let join: Element = Presence::new(PresenceType::None)
        .with_from(Jid::Full(LOUISE_FULL1.clone()))
        .with_to(Jid::Full(LOUISE_ROOM1_PART.clone()))
        .with_payloads(vec![Muc::new().into()])
        .into();

    let disco: Element = Iq {
        from: Some(Jid::Full(LOUISE_FULL1.clone())),
        to: Some(Jid::Full(LOUISE_ROOM1_PART.clone())),
        id: String::from("disco"),
        payload: IqType::Get(DiscoInfoQuery { node: None }.into()),
    }
    .into();

    let ping: Element = Iq {
        from: Some(Jid::Full(LOUISE_FULL1.clone())),
        to: Some(Jid::Full(LOUISE_ROOM1_PART.clone())),
        id: String::from("ping"),
        payload: IqType::Get(Ping {}.into()),
    }
    .into();

    let mut component = TestComponent::new(vec![join, disco, ping]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect_presence(Jid::Full(LOUISE_FULL1.clone()), |_| (), "Self-presence");
    component.expect_message(Jid::Full(LOUISE_FULL1.clone()), |_| (), "Subject");

    component.expect_iq(
        Jid::Full(LOUISE_FULL1.clone()),
        |iq| {
            if let IqType::Result(Some(el)) = iq.payload {
                if let Ok(result) = DiscoInfoResult::try_from(el) {
                    assert!(result.features.contains(&Feature {
                        var: String::from("http://jabber.org/protocol/muc#self-ping-optimization")
                    }));
                } else {
                    panic!("Should be a disco result");
                }
            } else {
                panic!("Should be a disco result");
            }
        },
        "Disco",
    );

    component.expect(Into::<Element>::into(
        Iq::empty_result(Jid::Full(LOUISE_FULL1.clone()), "ping")
            .with_from(Jid::Full(LOUISE_ROOM1_PART.clone())),
    ));

    handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn test_self_ping_participant_non_existing() {
    let realjid1 = Jid::Full(FullJid::from_str("foo@bar/qxx").unwrap());
    let roomjid = COMPONENT_JID.clone().with_node("room");
    let participant1 = roomjid.clone().with_resource("nick1");

    let ping: Element = Iq {
        from: Some(realjid1.clone()),
        to: Some(Jid::Full(participant1.clone())),
        id: String::from("ping"),
        payload: IqType::Get(Ping {}.into()),
    }
    .into();

    let mut component = TestComponent::new(vec![ping]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect(Into::<Element>::into(
        Iq::from_error(
            "ping",
            StanzaError {
                type_: ErrorType::Modify,
                defined_condition: DefinedCondition::NotAcceptable,
                by: Some(Jid::Bare(roomjid)),
                texts: BTreeMap::new(),
                other: None,
            },
        )
        .with_to(realjid1.clone())
        .with_from(Jid::Full(participant1.clone())),
    ));

    handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn test_ping_room() {
    let realjid1 = Jid::Full(FullJid::from_str("foo@bar/qxx").unwrap());
    let roomjid = COMPONENT_JID.clone().with_node("room");

    let ping: Element = Iq {
        from: Some(realjid1.clone()),
        to: Some(Jid::Bare(roomjid.clone())),
        id: String::from("ping"),
        payload: IqType::Get(Ping {}.into()),
    }
    .into();

    let mut component = TestComponent::new(vec![ping]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect_iq(
        realjid1.clone(),
        move |iq| {
            let from = roomjid.clone();
            let to = realjid1.clone();
            assert_eq!(iq.from.unwrap(), Jid::Bare(from));
            assert_eq!(iq.to.unwrap(), to);
            match iq.payload {
                IqType::Error(err) => {
                    assert_eq!(err.type_, ErrorType::Cancel);
                    assert_eq!(err.defined_condition, DefinedCondition::ServiceUnavailable);
                }
                payload => panic!("Unexpected payload for iq ping reply: {:?}", payload),
            }
        },
        "ServiceUnavailable iq error",
    );

    handle_stanza(&mut component, &mut rooms).await.unwrap();
}
