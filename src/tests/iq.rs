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
use crate::tests::templates::{COMPONENT_JID, LOUISE_FULL1, LOUISE_ROOM1_PART, ROOM1_BARE};

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use tokio_xmpp::{
	PrintRawXml, Stanza,
	jid::{BareJid, FullJid, Jid},
	minidom::Element,
	parsers::{
		disco::{DiscoInfoQuery, DiscoInfoResult, Feature},
		iq::Iq,
		muc::Muc,
		ping::Ping,
		presence::{Presence, Type as PresenceType},
		stanza_error::{DefinedCondition, ErrorType, StanzaError},
	},
};

#[tokio::test]
async fn unimplemented() {
	let disco = Iq::Get {
		from: Some(LOUISE_FULL1.clone().into()),
		to: Some(COMPONENT_JID.clone().into()),
		id: String::from("disco"),
		payload: Element::builder("x", "urn:example:unimplemented").build(),
	};

	let reply = Iq::from_error(
		"disco",
		StanzaError::new(
			ErrorType::Cancel,
			DefinedCondition::ServiceUnavailable,
			"en",
			"No handler defined for this kind of iq.",
		),
	)
	.with_from(COMPONENT_JID.clone().into())
	.with_to(LOUISE_FULL1.clone().into());

	let mut component = TestComponent::new(vec![disco]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect(reply);
	handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn self_ping_answer() {
	let join = Stanza::Presence(
		Presence::new(PresenceType::None)
			.with_from(LOUISE_FULL1.clone())
			.with_to(LOUISE_ROOM1_PART.clone())
			.with_payloads(vec![Muc::new().into()]),
	);

	let disco = Stanza::Iq(Iq::Get {
		from: Some(LOUISE_FULL1.clone().into()),
		to: Some(LOUISE_ROOM1_PART.clone().into()),
		id: String::from("disco"),
		payload: DiscoInfoQuery { node: None }.into(),
	});

	let ping = Stanza::Iq(Iq::Get {
		from: Some(LOUISE_FULL1.clone().into()),
		to: Some(LOUISE_ROOM1_PART.clone().into()),
		id: String::from("ping"),
		payload: Ping {}.into(),
	});

	let mut component = TestComponent::new(vec![join, disco, ping]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect_presence(LOUISE_FULL1.clone().into(), |_| (), "Self-presence");
	component.expect_message(LOUISE_FULL1.clone().into(), |_| (), "Subject");

	component.expect_iq(
		LOUISE_FULL1.clone().into(),
		|iq| {
			if let Iq::Result {
				payload: Some(el), ..
			} = iq
			{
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

	component.expect(
		Iq::empty_result(LOUISE_FULL1.clone().into(), "ping")
			.with_from(LOUISE_ROOM1_PART.clone().into()),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn self_ping_participant_non_existing() {
	let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
	let roomjid = ROOM1_BARE.clone();
	let participant1 = roomjid.with_resource_str("nick1").unwrap();

	let ping = Iq::Get {
		from: Some(realjid1.clone().into()),
		to: Some(participant1.clone().into()),
		id: String::from("ping"),
		payload: Ping {}.into(),
	};

	let mut component = TestComponent::new(vec![ping]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect(
		Iq::from_error(
			"ping",
			StanzaError {
				type_: ErrorType::Modify,
				defined_condition: DefinedCondition::NotAcceptable,
				by: Some(roomjid.into()),
				texts: BTreeMap::new(),
				other: None,
			},
		)
		.with_to(realjid1.into())
		.with_from(participant1.into()),
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();
}

#[tokio::test]
async fn ping_room() {
	let realjid1 = FullJid::from_str("foo@bar/qxx").unwrap();
	let roomjid = ROOM1_BARE.clone();

	let ping = Iq::Get {
		from: Some(realjid1.clone().into()),
		to: Some(roomjid.clone().into()),
		id: String::from("ping"),
		payload: Ping {}.into(),
	};

	let mut component = TestComponent::new(vec![ping]);
	let mut rooms: HashMap<BareJid, Room> = HashMap::new();

	component.expect_iq(
		realjid1.clone().into(),
		move |iq| {
			let from = roomjid.clone();
			let to = realjid1.clone();
			assert_eq!(iq.from().unwrap(), &Jid::from(from));
			assert_eq!(iq.to().unwrap(), &Jid::from(to));
			match iq {
				Iq::Error {
					error: StanzaError {
						type_,
						defined_condition,
						..
					},
					..
				} => {
					assert_eq!(type_, ErrorType::Cancel);
					assert_eq!(defined_condition, DefinedCondition::ServiceUnavailable);
				}
				_ => panic!("Unexpected payload for iq ping reply: {}", PrintRawXml(&iq)),
			}
		},
		"ServiceUnavailable iq error",
	);

	handle_stanza(&mut component, &mut rooms).await.unwrap();
}
