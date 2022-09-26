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

use std::marker::Send;
use std::ops::{Deref, DerefMut};
use std::pin::Pin;
use std::task::Context;

use async_trait::async_trait;
use futures::{task::Poll, Stream};
use log::debug;
use tokio_xmpp::Component as TokioXMPPComponent;
use xmpp_parsers::Element;

pub struct Component(TokioXMPPComponent);

impl Stream for Component {
    type Item = Element;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.0).poll_next(cx)
    }
}

#[async_trait]
impl ComponentTrait for Component {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
        let el: Element = el.into();
        debug!("SEND: {}", String::from(&el));
        self.0.send_stanza(el).await?;
        Ok(())
    }
}

#[async_trait]
impl ComponentTrait for &mut Component {
    async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
        let el: Element = el.into();
        debug!("SEND: {}", String::from(&el));
        self.0.send_stanza(el).await?;
        Ok(())
    }
}

impl Deref for Component {
    type Target = TokioXMPPComponent;

    fn deref(&self) -> &TokioXMPPComponent {
        &self.0
    }
}

impl DerefMut for Component {
    fn deref_mut(&mut self) -> &mut TokioXMPPComponent {
        &mut self.0
    }
}

impl Component {
    pub async fn new(jid: &str, password: &str, server: &str, port: u16) -> Result<Self, Error> {
        Ok(Component(
            TokioXMPPComponent::new(jid, password, server, port).await?,
        ))
    }
}
