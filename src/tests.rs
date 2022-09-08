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

use std::str::FromStr;

use crate::component::TestComponent;
use crate::handlers::handle_stanza;

use lazy_static::lazy_static;
use xmpp_parsers::{
    iq::{Iq, IqType},
    BareJid, Element, FullJid, Jid,
    stanza_error::{DefinedCondition, ErrorType, StanzaError},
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
    }.into();

    let reply: Element = Iq::from_error("disco", StanzaError::new(
        ErrorType::Cancel,
        DefinedCondition::ServiceUnavailable,
        "en",
        "No handler defined for this kind of iq.",
    ))
    .with_from(to)
    .with_to(from)
    .into();

    let mut component = TestComponent::new(vec![disco]);
    component.expect(reply);

    handle_stanza(&mut component).await.unwrap();

    component.assert();
}
