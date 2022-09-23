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
    disco::{DiscoInfoQuery, DiscoInfoResult, Feature},
    iq::{Iq, IqType},
    muc::Muc,
    ping::Ping,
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
}

#[tokio::test]
async fn test_self_ping_answer() {
    let realjid1 = Jid::Full(FullJid::from_str("foo@bar/qxx").unwrap());
    let roomjid = COMPONENT_JID.clone().with_node("room");
    let participant1 = Jid::Full(roomjid.clone().with_resource("nick1"));

    let join: Element = Presence::new(PresenceType::None)
        .with_from(realjid1.clone())
        .with_to(participant1.clone())
        .with_payloads(vec![Muc::new().into()])
        .into();

    let disco: Element = Iq {
        from: Some(realjid1.clone()),
        to: Some(participant1.clone()),
        id: String::from("disco"),
        payload: IqType::Get(DiscoInfoQuery { node: None }.into()),
    }
    .into();

    let ping: Element = Iq {
        from: Some(realjid1.clone()),
        to: Some(participant1.clone()),
        id: String::from("ping"),
        payload: IqType::Get(Ping {}.into()),
    }
    .into();

    let mut component = TestComponent::new(vec![join, disco, ping]);
    let mut rooms: HashMap<BareJid, Room> = HashMap::new();

    component.expect_presence(|_| (), "Self-presence");
    component.expect_message(|_| (), "Subject");

    component.expect_iq(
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
        Iq::empty_result(realjid1.clone(), "ping").with_from(participant1.clone()),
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

    component.expect(Into::<Element>::into(Iq::from_error(
        "ping",
        StanzaError {
            type_: ErrorType::Modify,
            defined_condition: DefinedCondition::NotAcceptable,
            by: Some(Jid::Bare(roomjid)),
            texts: BTreeMap::new(),
            other: None,
        },
    )));

    handle_stanza(&mut component, &mut rooms).await.unwrap();
}
