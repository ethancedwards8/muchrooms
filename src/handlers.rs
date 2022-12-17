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
use crate::room::Room;

use std::collections::{BTreeMap, HashMap};
use std::ops::ControlFlow;
use std::str::FromStr;

use futures::stream::StreamExt;
use log::{debug, error};
use xmpp_parsers::{
    disco::{DiscoInfoQuery, DiscoInfoResult, Feature, Identity},
    iq::{Iq, IqType},
    message::Message,
    muc::{
        user::{Affiliation, Item as MucItem, Reason, Role, Status as MucStatus},
        Muc, MucUser,
    },
    ns,
    ping::Ping,
    presence::{Presence, Type as PresenceType},
    stanza_error::{DefinedCondition, ErrorType, StanzaError},
    BareJid, Element, Jid,
};

async fn handle_iq_disco<C: ComponentTrait>(
    component: &mut C,
    iq: Iq,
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
            let reply = Iq::from_result(iq.id, Some(payload))
                .with_from(iq.to.unwrap())
                .with_to(iq.from.unwrap());
            component.send_stanza(reply).await?;
        }
        Ok(DiscoInfoQuery { .. }) => {
            let error = StanzaError::new(
                ErrorType::Modify,
                DefinedCondition::BadRequest,
                "en",
                String::from("Unknown disco#info node"),
            );
            let reply = Iq::from_error(iq.id, error)
                .with_from(iq.to.unwrap())
                .with_to(iq.from.unwrap());
            component.send_stanza(reply).await?;
        }
        Err(err) => error!("Failed to parse iq: {}", err),
    }

    Ok(())
}

async fn handle_iq_ping<C: ComponentTrait>(
    component: &mut C,
    iq: Iq,
    payload: Element,
    rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
    match Ping::try_from(payload) {
        Ok(_) => {
            let from = iq.from.clone().unwrap();
            let to = iq.to.unwrap();
            let success = Iq::empty_result(iq.from.as_ref().unwrap().clone(), iq.id.clone())
                .with_to(from.clone());

            // Pinging a participant. The resource needs to be currently joined.
            if let Jid::Full(participant) = to.clone() {
                // TODO: Reply from participant if joined and nick is correct
                let bare = BareJid::from(to.clone());
                if let Some(room) = rooms.get(&bare) &&
                   room.is_joined(&participant) &&
                   let Some(occupant) = room.occupants.get(&participant.resource) {
                    if occupant.contains(&from) {
                        let success = success.clone().with_from(Jid::Full(participant));
                        component.send_stanza(success).await?;
                        return Ok(());
                    }

                    return Ok(());
                }
            } else if let Jid::Bare(to) = to.clone() {
                // Pinging the component
                if to.node.is_none() {
                    let domain = BareJid::from_str(&to.domain).unwrap();
                    let success = success.clone().with_from(Jid::Bare(domain));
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
                iq.id,
                StanzaError {
                    type_: ErrorType::Modify,
                    defined_condition: DefinedCondition::NotAcceptable,
                    by: Some(Jid::Bare(BareJid::from(to.clone()))),
                    texts: BTreeMap::new(),
                    other: None,
                },
            )
            .with_to(from.clone())
            .with_from(to);
            component.send_stanza(error).await?;

            Ok(())
        }
        Err(err) => {
            error!("Failed to parse iq as ping: {}", err);
            Err(err.into())
        }
    }
}

async fn handle_iq<C: ComponentTrait>(
    component: &mut C,
    iq: Iq,
    rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
    match iq.payload {
        IqType::Get(ref payload) => {
            let iq_result = {
                if payload.is("query", ns::DISCO_INFO) {
                    handle_iq_disco(component, iq.clone(), payload.clone()).await
                } else if payload.is("ping", ns::PING) {
                    handle_iq_ping(component, iq.clone(), payload.clone(), rooms).await
                } else {
                    // We MUST answer unhandled get iqs with a service-unavailable error.
                    handle_unhandled_iq(
                        component,
                        iq.id.clone(),
                        iq.to.clone().unwrap(),
                        iq.from.clone().unwrap(),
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
                        iq.id,
                        iq.to.unwrap(),
                        iq.from.unwrap(),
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
    let iq: Element = Iq::from_error(id, error).with_from(from).with_to(to).into();
    component.send_stanza(iq).await
}

async fn handle_presence<C: ComponentTrait>(
    component: &mut C,
    presence: Presence,
    rooms: &mut HashMap<BareJid, Room>,
) -> Result<(), Error> {
    if presence.type_ == PresenceType::None {
        let muc =
            presence
                .payloads
                .clone()
                .into_iter()
                .try_for_each(|payload| match Muc::try_from(payload) {
                    Ok(muc) => ControlFlow::Break(muc),
                    _ => ControlFlow::Continue(()),
                });

        // TODO: check for features in the Muc element.

        // Presences to MUC come from resources not accounts
        if let Jid::Full(realjid) = presence.from.clone().unwrap() &&
           let Jid::Full(participant) = presence.to.clone().unwrap() {

            let roomjid = BareJid::from(participant.clone());

            // Room already exists
            if let Some(room) = rooms.get_mut(&roomjid) {
                debug!("Presence received to existing room: {}", &roomjid);
                if let ControlFlow::Break(_) = muc {
                    match room.add_session(component, presence.clone()).await {
                        Ok(_) => (),
                        Err(Error::NickAlreadyAssigned(nick)) => {
                            let error = Presence::new(PresenceType::Error)
                                .with_from(participant.clone())
                                .with_to(realjid.clone())
                                .with_payloads(vec![
                                    StanzaError::new(
                                        ErrorType::Cancel,
                                        DefinedCondition::Conflict,
                                        "en",
                                        format!("Nickname conflict: {}", nick),
                                    ).into()
                                ]);
                            component.send_stanza(error).await?;
                        },
                        err => err.unwrap(),
                    }
                } else if let ControlFlow::Continue(_) = muc {
                    match room.update_presence(component, presence.clone()).await {
                        Ok(()) => (),
                        Err(Error::ParticipantNotFound(_)) => {
                            let error = Presence::new(PresenceType::Unavailable)
                                .with_from(participant)
                                .with_to(realjid)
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
                                .into()]);
                            component.send_stanza(error).await?
                        },
                        err => err?,
                    }
                }
            } else {
                debug!("Presence received to new room: {}", &roomjid);
                let mut room = Room::new(roomjid.clone());
                room.add_session(component, presence.clone()).await.unwrap();
                let _ = rooms.insert(roomjid, room);
            }
        }
    } else if presence.type_ == PresenceType::Unavailable &&
      let Jid::Full(realjid) = presence.from.clone().unwrap() &&
      let Jid::Full(participant) = presence.to.clone().unwrap() {

        let roomjid = BareJid::from(participant.clone());

        let error = Presence::new(PresenceType::Error)
            .with_from(participant.clone())
            .with_to(realjid.clone())
            .with_payloads(vec![
                StanzaError::new(
                    ErrorType::Cancel,
                    DefinedCondition::ServiceUnavailable,
                    "en",
                    "Occupant does not exist",
                ).into()
            ]);
        if let Some(mut room) = rooms.remove(&roomjid) {
            match room.remove_session(component, presence.clone()).await {
                Ok(()) => (),
                Err(Error::NonexistantSession(_)) => {
                    component.send_stanza(error).await.unwrap();
                },
                Err(err) => Err(err).unwrap(),
            }

            // Add the room back
            if !room.occupants.is_empty() {
                rooms.insert(roomjid, room);
            }
        }
    }

    Ok(())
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
    while let Some(elem) = component.next().await {
        debug!("RECV {}", String::from(&elem));
        if elem.is("iq", ns::COMPONENT_ACCEPT) {
            let iq = Iq::try_from(elem).unwrap();
            handle_iq(component, iq, rooms).await?;
        } else if elem.is("message", ns::COMPONENT_ACCEPT) {
            let message = Message::try_from(elem).unwrap();
            handle_message(component, message).await?;
        } else if elem.is("presence", ns::COMPONENT_ACCEPT) {
            let presence = Presence::try_from(elem).unwrap();
            handle_presence(component, presence, rooms).await?;
        }
    }

    Ok(())
}
