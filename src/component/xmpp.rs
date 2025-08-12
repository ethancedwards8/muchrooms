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
use futures::{Stream, task::Poll};
use log::debug;
use tokio_xmpp::{
	Component as TokioXmppComponent, PrintRawXml, Stanza,
	connect::{DnsConfig, TcpServerConnector},
	xmlstream::Timeouts,
};

pub struct Component(TokioXmppComponent<TcpServerConnector>);

impl Stream for Component {
	type Item = Stanza;

	fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<Self::Item>> {
		Pin::new(&mut self.0).poll_next(cx)
	}
}

#[async_trait]
impl ComponentTrait for Component {
	async fn send_stanza<S: Into<Stanza> + Send>(&mut self, st: S) -> Result<(), Error> {
		let st: Stanza = st.into();
		debug!("SEND: {}", PrintRawXml(&st));
		self.0.send_stanza(st).await?;
		Ok(())
	}
}

#[async_trait]
impl ComponentTrait for &mut Component {
	async fn send_stanza<S: Into<Stanza> + Send>(&mut self, st: S) -> Result<(), Error> {
		let st: Stanza = st.into();
		debug!("SEND: {}", PrintRawXml(&st));
		self.0.send_stanza(st).await?;
		Ok(())
	}
}

impl Deref for Component {
	type Target = TokioXmppComponent<TcpServerConnector>;

	fn deref(&self) -> &TokioXmppComponent<TcpServerConnector> {
		&self.0
	}
}

impl DerefMut for Component {
	fn deref_mut(&mut self) -> &mut TokioXmppComponent<TcpServerConnector> {
		&mut self.0
	}
}

impl Component {
	pub async fn new(jid: &str, password: &str) -> Result<Self, Error> {
		let config = DnsConfig::no_srv("127.0.0.1", 5347);
		Ok(Component(
			TokioXmppComponent::new_plaintext(jid, password, config, Timeouts::tight()).await?,
		))
	}
}
