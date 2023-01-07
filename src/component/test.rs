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
use diff;
use futures::{task::Poll, Stream};
use log::debug;
use syntect::{
	easy::HighlightLines,
	highlighting::{Style, ThemeSet},
	parsing::SyntaxSet,
	util::{as_24_bit_terminal_escaped, LinesWithEndings},
};
use xmpp_parsers::{iq::Iq, message::Message, presence::Presence, Element, Jid};

enum Expect {
	/// Simple Element
	Element(TestElement),
	/// Callback taking an Iq, with a description alongside
	Iq(Box<dyn FnOnce(Iq) + Send + 'static>, String),
	/// Callback taking a Presence, with a description alongside
	Presence(Box<dyn FnOnce(Presence) + Send + 'static>, String),
	/// Callback taking a Message, with a description alongside
	Message(Box<dyn FnOnce(Message) + Send + 'static>, String),
}

impl fmt::Debug for Expect {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "Expect::")?;
		match self {
			Expect::Element(el) => write!(f, "Element({})", String::from(el)),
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

#[derive(Debug)]
pub struct Component {
	in_buffer: VecDeque<TestElement>,
	expect_buffer: HashMap<Jid, VecDeque<Expect>>,
}

impl Component {
	pub fn new(in_buffer: Vec<Element>) -> Self {
		let _ = env_logger::builder().is_test(true).try_init();

		Component {
			in_buffer: VecDeque::from(
				in_buffer
					.into_iter()
					.map(|el| TestElement(el))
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
	pub fn expect<E: Into<TestElement>>(&mut self, el: E) {
		let element: TestElement = el.into();
		let dest: Jid = match element.attr("to") {
			Some(to) => to.parse().unwrap(),
			None => panic!("A destination Jid is needed on expected stanzas"),
		};

		self.add_expect(dest, Expect::Element(element.into()))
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

	fn hl<S: Into<String>>(element: S) -> String {
		let ps = SyntaxSet::load_defaults_newlines();
		let syntax = ps.find_syntax_by_extension("xml").unwrap();
		let ts = ThemeSet::load_defaults();

		let mut buf = String::new();
		let mut h = HighlightLines::new(syntax, &ts.themes["Solarized (dark)"]);
		for line in LinesWithEndings::from(&element.into()) {
			let ranges: Vec<(Style, &str)> = h.highlight_line(line, &ps).unwrap();
			let escaped = as_24_bit_terminal_escaped(&ranges[..], false);
			buf.push_str(escaped.as_str());
		}
		buf.push_str("\x1b[0m");
		buf
	}

	fn hl_bg(color: String) -> String {
		format!("{}{}", color, "\x1b[48;5;8m")
	}

	fn compare_hl(expected: &str, actual: &str) -> String {
		let hl_expected = Component::hl(expected.clone());
		let hl_actual = Component::hl(actual.clone());

		if expected == actual {
			return format!(
				"\nexpected: `{}`\n  \x1b[31mactual\x1b[0m: `{}`\n",
				hl_expected, hl_actual
			);
		}

		let mut buf_expected = String::new();
		let mut buf_actual = String::new();
		let mut last_color: Option<String> = None;
		let mut color_start = false;
		let mut color_added = false;
		let mut clear_bg = false;
		for diff in diff::chars(&hl_expected, &hl_actual) {
			match diff {
				diff::Result::Both(l, r) => {
					if clear_bg {
						buf_expected.push_str("\x1b[49m");
						buf_actual.push_str("\x1b[49m");
						clear_bg = false;
					}

					if l == '\x1b' {
						last_color = Some(String::from(l));
						color_start = true;
					} else if color_start {
						if l == 'm' {
							color_start = false;
						}

						last_color = last_color.clone().map(|mut c| {
							c.push(l);
							c
						});
					}

					buf_expected.push(l);
					buf_actual.push(r);
				}
				ref result @ diff::Result::Left(ref c)
				| ref result @ diff::Result::Right(ref c) => {
					clear_bg = true;

					if *c == '\x1b' {
						last_color = Some(String::from(*c));
						color_start = true;
						color_added = false;
					} else if color_start {
						last_color = last_color.clone().map(|mut color| {
							color.push(*c);
							color
						});
					}

					if ! color_added && ! color_start && let Some(ref color) = last_color {
						buf_expected.push_str(format!("{}", Component::hl_bg(color.clone())).as_str());
						color_added = true;
					}

					if color_start && *c == 'm' {
						color_start = false;
					}

					match result {
						diff::Result::Left(_) => buf_expected.push(*c),
						diff::Result::Right(_) => buf_actual.push(*c),
						_ => unreachable!(),
					}
				}
			}
		}

		format!(
			"\nexpected: `{}`\n  \x1b[31mactual\x1b[0m: `{}`\n",
			buf_expected, buf_actual
		)
	}

	fn send_stanza_inner<E: Into<TestElement> + Send>(&mut self, el: E) -> Result<(), Error> {
		let out: TestElement = el.into();
		let dest: Jid = match out.attr("to") {
			Some(to) => to.parse().unwrap(),
			None => panic!("A destination Jid is needed on outgoing stanzas"),
		};

		let empty_buf = match self.expect_buffer.get_mut(&dest) {
			Some(buf) => {
				let expected = buf.pop_front();

				match expected {
					Some(expected) => match expected {
						Expect::Element(el) => {
							let (expected, actual) = (String::from(&el), String::from(&out));
							debug!("{}", Component::compare_hl(&expected, &actual));
							if expected != actual {
								panic!("assertion failed: `(actual == expected)`")
							}
						}
						Expect::Iq(cb, _) => match Iq::try_from(out.0.clone()) {
							Ok(iq) => cb(iq),
							_ => panic!(
								"Mismatch stanza type. Expected iq, got: {}",
								Component::hl(String::from(&out))
							),
						},
						Expect::Message(cb, _) => match Message::try_from(out.0.clone()) {
							Ok(message) => cb(message),
							_ => panic!(
								"Mismatch stanza type. Expected message, got: {}",
								Component::hl(String::from(&out))
							),
						},
						Expect::Presence(cb, _) => match Presence::try_from(out.0.clone()) {
							Ok(presence) => cb(presence),
							_ => panic!(
								"Mismatch stanza type. Expected presence, got: {}",
								Component::hl(String::from(&out))
							),
						},
					},
					None => panic!(
						"Missing matching expected element: {:?}",
						Component::hl(&out)
					),
				};
				// Do we need to remove the empty VecDeque from the HashMap?
				buf.is_empty()
			}
			None => panic!(
				"Missing matching expected element: {:?}",
				Component::hl(&out)
			),
		};

		if empty_buf {
			self.expect_buffer.remove(&dest);
		}

		Ok(())
	}
}

impl Stream for Component {
	type Item = Element;

	fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context) -> Poll<Option<Self::Item>> {
		while self.in_buffer.len() > 0 {
			return Poll::Ready(self.in_buffer.pop_front().map(|el| el.0));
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
	async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
		self.send_stanza_inner(el.into())
	}
}

#[async_trait]
impl ComponentTrait for &mut Component {
	async fn send_stanza<E: Into<Element> + Send>(&mut self, el: E) -> Result<(), Error> {
		self.send_stanza_inner(el.into())
	}
}
