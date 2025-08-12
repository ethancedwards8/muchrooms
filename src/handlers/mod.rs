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

mod presence;

use crate::handlers::presence::handle_presence;

use crate::component::ComponentTrait;
use crate::error::Error;
use crate::room::Room;

use std::collections::{BTreeMap, HashMap};

use futures::stream::StreamExt;
use log::{debug, error};
use tokio_xmpp::{
	PrintRawXml, Stanza,
	jid::{BareJid, FullJid, Jid},
	minidom::Element,
	parsers::{
		disco::{DiscoInfoQuery, DiscoInfoResult, Feature, Identity},
		iq::Iq,
		message::Message,
		ns,
		stanza_error::{DefinedCondition, ErrorType, StanzaError},
	},
};

async fn handle_iq_disco<C: ComponentTrait>(
	component: &mut C,
	from: Jid,
	to: Jid,
	id: &str,
	payload: Element,
) -> Result<(), Error> {
	match DiscoInfoQuery::try_from(payload) {
		Ok(DiscoInfoQuery { node }) if node.is_none() => {
			let identities = vec![Identity::new("conference", "text", "en", "Hanabi")];
			let features = vec![
				Feature::new("http://jabber.org/protocol/disco#info"),
				Feature::new("http://jabber.org/protocol/muc#self-ping-optimization"),
				Feature::new("xmpp:bouah.net:hanabi:muc:0"),
			];
			let extensions = Vec::new();
			let payload = DiscoInfoResult {
				node: None,
				identities,
				features,
				extensions,
			};
			let reply = Iq::from_result(id, Some(payload))
				.with_from(to.clone())
				.with_to(from.clone());
			component.send_stanza(reply).await?;
		}
		Ok(DiscoInfoQuery { .. }) => {
			let error = StanzaError::new(
				ErrorType::Modify,
				DefinedCondition::BadRequest,
				"en",
				String::from("Unknown disco#info node"),
			);
			let reply = Iq::from_error(id, error)
				.with_from(to.clone())
				.with_to(from.clone());
			component.send_stanza(reply).await?;
		}
		Err(err) => error!("Failed to parse iq: {}", err),
	}

	Ok(())
}

async fn handle_iq_ping<C: ComponentTrait>(
	component: &mut C,
	from: Jid,
	to: Jid,
	id: &str,
	rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
	let success = Iq::Result {
		from: None,
		to: Some(from.clone()),
		id: id.to_string(),
		payload: None,
	};

	// Pinging a participant. The resource needs to be currently joined.
	if let Ok(participant) = to.try_as_full() {
		// TODO: Reply from participant if joined and nick is correct
		let bare = BareJid::from(to.clone().to_bare());
		let nick = participant.resource().as_str();
		if let Some(room) = rooms.get(&bare)
			&& room.is_joined(&*participant)
			&& let Some(occupant) = room.occupants.get(nick)
		{
			if occupant.contains(&from) {
				let success = success
					.clone()
					.with_from(FullJid::from(participant.clone()).into());
				component.send_stanza(success).await?;
				return Ok(());
			}

			return Ok(());
		}
	} else {
		let to = to.to_bare();
		// Pinging the component
		if to.node().is_none() {
			let domain = Jid::from_parts(None, to.domain(), None);
			let success = success.clone().with_from(domain);
			component.send_stanza(success).await?;
		// Pinging a room. User is required to have an affiliation other than none if
		// member-only.
		} else {
			return Err(Error::UnhandledIq(String::from(
				"Pinging a room is not yet supported",
			)));
		}

		return Ok(());
	}

	let error = Iq::from_error(
		id,
		StanzaError {
			type_: ErrorType::Modify,
			defined_condition: DefinedCondition::NotAcceptable,
			by: Some(to.to_bare().into()),
			texts: BTreeMap::new(),
			other: None,
		},
	)
	.with_to(from.clone())
	.with_from(to.clone());
	component.send_stanza(error).await?;

	Ok(())
}

async fn handle_iq<C: ComponentTrait>(
	component: &mut C,
	iq: Iq,
	rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
	match iq {
		Iq::Get {
			ref from,
			ref to,
			ref id,
			ref payload,
		} => {
			let iq_result = {
				if from.is_none() || to.is_none() {
					panic!(
						"Iq with empty @from and/or @to received. {}",
						PrintRawXml(&iq)
					);
				}

				let to = to.clone().unwrap();
				let from = from.clone().unwrap();

				if payload.is("query", ns::DISCO_INFO) {
					handle_iq_disco(component, from.clone(), to.clone(), &id, payload.clone()).await
				} else if payload.is("ping", ns::PING) {
					handle_iq_ping(component, from.clone(), to.clone(), &id, rooms).await
				} else {
					// We MUST answer unhandled get iqs with a service-unavailable error.
					handle_unhandled_iq(
						component,
						id.to_string(),
						to.clone(),
						from.clone(),
						"en",
						"No handler defined for this kind of iq.",
					)
					.await
				}
			};

			match iq_result {
				Ok(()) => (),
				Err(Error::UnhandledIq(desc)) => {
					handle_unhandled_iq(
						component,
						id.to_string(),
						to.clone().unwrap(),
						from.clone().unwrap(),
						"en",
						desc.as_str(),
					)
					.await?
				}
				err => err?,
			}
		}
		_ => error!("Not handled iq: {:?}", iq),
	}

	Ok(())
}

async fn handle_unhandled_iq<C: ComponentTrait>(
	component: &mut C,
	id: String,
	from: Jid,
	to: Jid,
	lang: &str,
	desc: &str,
) -> Result<(), Error> {
	let error = StanzaError::new(
		ErrorType::Cancel,
		DefinedCondition::ServiceUnavailable,
		lang,
		desc,
	);
	let iq = Iq::from_error(id, error).with_from(from).with_to(to);
	component.send_stanza(Stanza::Iq(iq)).await
}

async fn handle_message<C: ComponentTrait>(
	_component: &mut C,
	_message: Message,
) -> Result<(), Error> {
	Ok(())
}

pub async fn handle_stanza<C: ComponentTrait>(
	component: &mut C,
	rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
	while let Some(st) = component.next().await {
		debug!("RECV {}", PrintRawXml(&st));
		match st {
			Stanza::Iq(iq) => {
				handle_iq(component, iq, rooms).await?;
			}
			Stanza::Message(message) => {
				handle_message(component, message).await?;
			}
			Stanza::Presence(presence) => {
				handle_presence(component, presence, rooms).await?;
			}
		}
	}

	Ok(())
}
