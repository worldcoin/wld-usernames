#![allow(clippy::pub_underscore_fields)]

use alloy::{
	primitives::U256,
	sol_types::{sol, SolCall},
};
use anyhow::bail;

use crate::utils::decode_ens_name;

sol! {
	#![sol(alloy_sol_types = ::alloy::sol_types)]

	function resolve(
		bytes calldata name,
		bytes calldata data
	);

	function addr(bytes node) returns (bytes memory);
	function addr(bytes32 node) returns (bytes memory);
	function addr(bytes32 node, uint coinType) returns (bytes memory);
	function text(bytes32 node, string key) returns (string);

	struct GatewayResponse {
		address sender;
		uint256 expiresAt;
		bytes32 requestHash;
		bytes32 responseHash;
	}
}

pub enum Method {
	Abi,
	Name,
	PubKey,
	ContentHash,
	Addr(Vec<u8>),
	AddrMultichain(Vec<u8>, U256),
	InterfaceImplementer,
	Text(Vec<u8>, String),
}

impl resolveCall {
	pub fn parse_name(&self) -> anyhow::Result<String> {
		decode_ens_name(&String::from_utf8(self.name.to_vec())?)
	}

	pub fn parse_method(&self) -> anyhow::Result<Method> {
		let method = match hex::encode(&self.data[..4]).as_str() {
			"2203ab56" => Method::Abi,
			"691f3431" => Method::Name,
			"c8690233" => Method::PubKey,
			"bc1c58d1" => Method::ContentHash,
			"85337958" => {
				let addr = addr_0Call::abi_decode(&self.data, true)?;
				Method::Addr(addr.node.to_vec())
			},
			"3b3b57de" => {
				let addr = addr_1Call::abi_decode(&self.data, true)?;
				Method::Addr(addr.node.to_vec())
			},
			"f1cb7e06" => {
				let addr = addr_2Call::abi_decode(&self.data, true)?;
				Method::AddrMultichain(addr.node.to_vec(), addr.coinType)
			},
			"b8f2bbb4" => Method::InterfaceImplementer,
			"59d1d43c" => {
				let addr = textCall::abi_decode(&self.data, true)?;
				Method::Text(addr.node.to_vec(), addr.key)
			},
			_ => {
				tracing::error!("invalid method {:?}", hex::encode(&self.data[..4]).as_str());
				bail!("invalid method {:?}", hex::encode(&self.data[..4]).as_str())
			},
		};

		Ok(method)
	}
}

#[cfg(test)]
mod tests {
	use alloy::primitives::{Bytes, B256};

	use super::*;

	fn resolve_request(data: Vec<u8>) -> resolveCall {
		resolveCall {
			name: Bytes::new(),
			data: data.into(),
		}
	}

	#[test]
	fn multichain_addr_keeps_the_coin_type() {
		let node = B256::repeat_byte(0x11);
		let data = addr_2Call {
			node,
			coinType: U256::from(0),
		}
		.abi_encode();

		let method = resolve_request(data).parse_method().unwrap();

		assert!(matches!(
			method,
			Method::AddrMultichain(parsed_node, coin_type)
				if parsed_node == node.to_vec() && coin_type == U256::ZERO
		));
	}

	#[test]
	fn legacy_addr_is_not_multichain() {
		let data = addr_1Call {
			node: B256::repeat_byte(0x11),
		}
		.abi_encode();

		let method = resolve_request(data).parse_method().unwrap();

		assert!(matches!(method, Method::Addr(_)));
	}
}
