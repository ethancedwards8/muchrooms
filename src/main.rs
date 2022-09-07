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

#![feature(once_cell)]

mod error;
mod types;

use crate::types::{send_stanza, Nick, Room, ROOMS};

use std::env::args;
use std::ops::ControlFlow;
use std::process::exit;

use env_logger;
use futures::stream::StreamExt;
use log::{debug, error, info};
use tokio_xmpp::Component;
use xmpp_parsers::{
    disco::{DiscoInfoQuery, DiscoInfoResult, Feature, Identity},
    iq::{Iq, IqType},
    message::Message,
    muc::Muc,
    ns,
    presence::Presence,
    stanza_error::{DefinedCondition, ErrorType, StanzaError},
    BareJid, Element, Jid,
};

async fn handle_iq_disco(component: &mut Component, iq: Iq, payload: Element) {
    match DiscoInfoQuery::try_from(payload) {
        Ok(DiscoInfoQuery { node }) if node.is_none() => {
            let identities = vec![Identity::new("conference", "text", "en", "Hanabi")];
            let features = vec![
                Feature::new("http://jabber.org/protocol/disco#info"),
                Feature::new("xmpp:bouah.net:hanabi:muc:0"),
            ];
            let extensions = Vec::new();
            let payload = DiscoInfoResult {
                node: None,
                identities,
                features,
                extensions,
            };
            let reply = Iq::from_result(iq.id, Some(payload))
                .with_from(iq.to.unwrap())
                .with_to(iq.from.unwrap());
            send_stanza(component, reply).await.unwrap();
        }
        Ok(DiscoInfoQuery { .. }) => {
            let error = StanzaError::new(
                ErrorType::Modify,
                DefinedCondition::BadRequest,
                "en",
                format!("Unknown disco#info node"),
            );
            let reply = Iq::from_error(iq.id, error)
                .with_from(iq.to.unwrap())
                .with_to(iq.from.unwrap());
            send_stanza(component, reply).await.unwrap();
        }
        Err(err) => error!("Failed to parse iq: {}", err),
    }
}

async fn handle_iq(component: &mut Component, iq: Iq) {
    match iq.payload {
        IqType::Get(ref payload) => {
            if payload.is("query", ns::DISCO_INFO) {
                handle_iq_disco(component, iq.clone(), payload.clone()).await
            } else {
                // We MUST answer unhandled get iqs with a service-unavailable error.
                let error = StanzaError::new(
                    ErrorType::Cancel,
                    DefinedCondition::ServiceUnavailable,
                    "en",
                    "No handler defined for this kind of iq.",
                );
                let iq = Iq::from_error(iq.id, error)
                    .with_from(iq.to.unwrap())
                    .with_to(iq.from.unwrap())
                    .into();
                let _ = component.send_stanza(iq).await;
            }
        }
        _ => error!("Not handled iq: {:?}", iq),
    }
}

async fn handle_presence(component: &mut Component, presence: Presence) {
    let muc = presence
        .payloads
        .into_iter()
        .try_for_each(|payload| match Muc::try_from(payload) {
            Ok(muc) => ControlFlow::Break(muc),
            _ => ControlFlow::Continue(()),
        });

    if let ControlFlow::Continue(_) = muc {
        return;
    }

    // Presences to MUC come from resources not accounts
    if let Jid::Full(realjid) = presence.from.unwrap() &&
       let Jid::Full(participant) = presence.to.unwrap() {

        let roomjid = BareJid::from(participant.clone());
        let nick: Nick = participant.resource.clone();

        // Room already exists
        if let Some(room) = unsafe { ROOMS.lock().unwrap().get_mut(&roomjid) } {
            debug!("Presence received to existing room: {}", &roomjid);
            room.add_session(component, realjid, nick).await.unwrap();
        } else {
            debug!("Presence received to new room: {}", &roomjid);
            let mut room = Room::new(roomjid.clone());
            room.add_session(component, realjid, nick).await.unwrap();
            let _ = unsafe { ROOMS.lock().unwrap().insert(roomjid, room) };
        }
    }
}

async fn handle_message(_component: &mut Component, _message: Message) {}

#[tokio::main]
async fn main() {
    let args: Vec<String> = args().collect();
    if args.len() != 3 {
        println!("Usage: {} <jid> <password>", args[0]);
        exit(1);
    }

    let jid = &args[1];
    let passwd = &args[2];
    let server = "::1";
    let port = 5347u16;

    env_logger::init();

    let mut component = Component::new(jid, passwd, server, port).await.unwrap();
    info!("Online as {}!", component.jid);

    while let Some(elem) = component.next().await {
        debug!("RECV {}", String::from(&elem));
        if elem.is("iq", ns::COMPONENT_ACCEPT) {
            let iq = Iq::try_from(elem).unwrap();
            handle_iq(&mut component, iq).await;
        } else if elem.is("message", ns::COMPONENT_ACCEPT) {
            let message = Message::try_from(elem).unwrap();
            handle_message(&mut component, message).await;
        } else if elem.is("presence", ns::COMPONENT_ACCEPT) {
            let presence = Presence::try_from(elem).unwrap();
            handle_presence(&mut component, presence).await;
        }
    }
}
