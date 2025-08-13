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

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::marker::Send;
use std::ops::Deref;
use std::pin::Pin;
use std::task::Context;
use std::thread;

use async_trait::async_trait;
use futures::{Stream, task::Poll};
use log::debug;
use tokio_xmpp::{
	PrintRawXml, Stanza,
	jid::Jid,
	minidom::Element,
	parsers::{iq::Iq, message::Message, ns, presence::Presence},
};

enum Expect {
	/// Simple Stanza
	Stanza(Stanza),
	/// Callback taking an Iq with a description alongside
	Iq(Box<dyn FnOnce(Iq) + Send + 'static>, String),
	/// Callback taking a Message with a description alongside
	Message(Box<dyn FnOnce(Message) + Send + 'static>, String),
	/// Callback taking a Presence with a description alongside
	Presence(Box<dyn FnOnce(Presence) + Send + 'static>, String),
}

impl fmt::Debug for Expect {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "Expect::")?;
		match self {
			Expect::Stanza(st) => write!(f, "Stanza({})", PrintRawXml(st)),
			Expect::Iq(_, desc) => write!(f, "Iq(<cb>, {})", desc),
			Expect::Message(_, desc) => write!(f, "Message(<cb>, {})", desc),
			Expect::Presence(_, desc) => write!(f, "Presence(<cb>, {})", desc),
		}
	}
}

#[derive(Clone, Eq, PartialEq)]
pub struct TestElement(pub Element);

impl Deref for TestElement {
	type Target = Element;

	fn deref(&self) -> &Self::Target {
		&self.0
	}
}

impl fmt::Debug for TestElement {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}", String::from(&self.0))
	}
}

impl fmt::Display for TestElement {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}", String::from(&self.0))
	}
}

impl From<&TestElement> for String {
	fn from(elem: &TestElement) -> Self {
		format!("{}", elem)
	}
}

impl From<Element> for TestElement {
	fn from(elem: Element) -> Self {
		Self(elem)
	}
}

impl From<TestElement> for Element {
	fn from(elem: TestElement) -> Self {
		elem.0
	}
}

impl From<Iq> for TestElement {
	fn from(elem: Iq) -> Self {
		Self(Element::from(elem))
	}
}

impl From<Presence> for TestElement {
	fn from(elem: Presence) -> Self {
		Self(Element::from(elem))
	}
}

impl From<Message> for TestElement {
	fn from(elem: Message) -> Self {
		Self(Element::from(elem))
	}
}

impl From<TestElement> for Stanza {
	fn from(elem: TestElement) -> Self {
		if elem.0.is("iq", ns::DEFAULT_NS) {
			let iq = Iq::try_from(elem.0).unwrap();
			return Stanza::Iq(iq);
		}
		if elem.0.is("message", ns::DEFAULT_NS) {
			let msg = Message::try_from(elem.0).unwrap();
			return Stanza::Message(msg);
		}
		if elem.0.is("presence", ns::DEFAULT_NS) {
			let presence = Presence::try_from(elem.0).unwrap();
			return Stanza::Presence(presence);
		} else {
			unreachable!()
		}
	}
}

#[derive(Debug)]
pub struct Component {
	in_buffer: VecDeque<Stanza>,
	expect_buffer: HashMap<Jid, VecDeque<Expect>>,
}

impl Component {
	pub fn new<S: Into<Stanza>>(in_buffer: Vec<S>) -> Self {
		let _ = env_logger::builder().is_test(true).try_init();

		Component {
			in_buffer: VecDeque::from(
				in_buffer
					.into_iter()
					.map(|st| Into::<Stanza>::into(st))
					.collect::<Vec<_>>(),
			),
			expect_buffer: HashMap::new(),
		}
	}

	fn add_expect(&mut self, stream: Jid, expect: Expect) {
		match self.expect_buffer.get_mut(&stream) {
			Some(buf) => buf.push_back(expect),
			None => {
				let mut buf = VecDeque::new();
				buf.push_back(expect);
				self.expect_buffer.insert(stream, buf);
			}
		}
	}

	/// Adds elements to be expected, in the order they're being added
	pub fn expect<S: Into<Stanza>>(&mut self, st: S) {
		let stanza: Stanza = st.into();

		let dest: Jid = {
			let to = match stanza {
				Stanza::Iq(ref iq) => match iq {
					Iq::Get { to, .. }
					| Iq::Set { to, .. }
					| Iq::Error { to, .. }
					| Iq::Result { to, .. } => to,
				},
				Stanza::Message(Message { ref to, .. }) => to,
				Stanza::Presence(Presence { ref to, .. }) => to,
			};

			match to {
				Some(to) => to.clone(),
				None => panic!("A destination Jid is needed on outgoing stanzas"),
			}
		};

		self.add_expect(dest, Expect::Stanza(stanza))
	}

	pub fn expect_iq<F: FnOnce(Iq) + Send + 'static, S: Into<String>>(
		&mut self,
		stream: Jid,
		callback: F,
		desc: S,
	) {
		self.add_expect(stream, Expect::Iq(Box::new(callback), desc.into()))
	}

	pub fn expect_message<F: FnOnce(Message) + Send + 'static, S: Into<String>>(
		&mut self,
		stream: Jid,
		callback: F,
		desc: S,
	) {
		self.add_expect(stream, Expect::Message(Box::new(callback), desc.into()))
	}

	pub fn expect_presence<F: FnOnce(Presence) + Send + 'static, S: Into<String>>(
		&mut self,
		stream: Jid,
		callback: F,
		desc: S,
	) {
		self.add_expect(stream, Expect::Presence(Box::new(callback), desc.into()))
	}

	fn send_stanza_inner<S: Into<Stanza> + Send>(&mut self, st: S) -> Result<(), Error> {
		let actual: Stanza = st.into();

		let dest: Jid = {
			let to = match actual {
				Stanza::Iq(ref iq) => match iq {
					Iq::Get { to, .. }
					| Iq::Set { to, .. }
					| Iq::Error { to, .. }
					| Iq::Result { to, .. } => to,
				},
				Stanza::Message(Message { ref to, .. }) => to,
				Stanza::Presence(Presence { ref to, .. }) => to,
			};

			match to {
				Some(to) => to.clone(),
				None => panic!("A destination Jid is needed on outgoing stanzas"),
			}
		};

		let empty_buf = match self.expect_buffer.get_mut(&dest) {
			Some(buf) => {
				let expected = buf.pop_front();

				match expected {
					Some(expected) => match (expected, actual) {
						(Expect::Stanza(expected), actual) => {
							if expected != actual {
								debug!(
									"Expected: {}\nActual: {}",
									PrintRawXml(&expected),
									PrintRawXml(&actual),
								);
								panic!("assertion failed: `(actual == expected)`")
							}
						}
						(Expect::Iq(cb, _), Stanza::Iq(iq)) => cb(iq),
						(Expect::Iq(_, _), st) => {
							panic!(
								"Mismatch stanza type. Expected iq, got: {}",
								PrintRawXml(&st),
							)
						}
						(Expect::Message(cb, _), Stanza::Message(msg)) => cb(msg),
						(Expect::Message(_, _), st) => {
							panic!(
								"Mismatch stanza type. Expected message, got: {}",
								PrintRawXml(&st),
							)
						}
						(Expect::Presence(cb, _), Stanza::Presence(presence)) => cb(presence),
						(Expect::Presence(_, _), st) => {
							panic!(
								"Mismatch stanza type. Expected presence, got: {}",
								PrintRawXml(&st),
							)
						}
					},
					None => panic!(
						"Missing matching expected element: {}",
						PrintRawXml(&actual)
					),
				};
				// Do we need to remove the empty VecDeque from the HashMap?
				buf.is_empty()
			}
			None => panic!(
				"Missing matching expected element: {}",
				PrintRawXml(&actual)
			),
		};

		if empty_buf {
			self.expect_buffer.remove(&dest);
		}

		Ok(())
	}
}

impl Stream for Component {
	type Item = Stanza;

	fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context) -> Poll<Option<Self::Item>> {
		while self.in_buffer.len() > 0 {
			return Poll::Ready(self.in_buffer.pop_front());
		}

		Poll::Ready(None)
	}
}

impl Drop for Component {
	fn drop(&mut self) {
		// Don't assert if we're already panicking. Rustc displays a huge backtrace when "panicked
		// while panicking" even when nobody asks for it (RUST_BACKTRACE unset). Let the error
		// appear if there isn't any other error.
		if !thread::panicking() {
			assert!(
				self.expect_buffer.is_empty(),
				"Remaining expected elements in the buffer"
			);
		}
	}
}

#[async_trait]
impl ComponentTrait for Component {
	async fn send_stanza<S: Into<Stanza> + Send>(&mut self, st: S) -> Result<(), Error> {
		self.send_stanza_inner(st.into())
	}
}

#[async_trait]
impl ComponentTrait for &mut Component {
	async fn send_stanza<S: Into<Stanza> + Send>(&mut self, st: S) -> Result<(), Error> {
		self.send_stanza_inner(st.into())
	}
}
