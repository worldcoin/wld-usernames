use alloy::{
	primitives::{keccak256, Address, Bytes as AbiBytes, U256, U64},
	signers::{local::PrivateKeySigner, Signature, Signer},
	sol_types::{SolCall, SolValue},
};
use axum::{
	body::Bytes,
	extract::{Extension, Path},
};
use axum_jsonschema::Json;
use chrono::{TimeDelta, Utc};
use serde_json::from_slice;
use std::{str::FromStr, sync::Arc};
use tracing::{info_span, Instrument};

use crate::{
	config::{Config, ConfigExt, Db},
	types::{ENSErrorResponse, ENSQueryPayload, ENSResponse, Method, Name, ResolveRequest},
	utils::namehash,
};

const ETHEREUM_COIN_TYPE: U256 = U256::from_limbs([60, 0, 0, 0]);
// ENSIP-11: EVM coin type = 0x80000000 | chain id (World Chain = 480).
const WORLD_CHAIN_COIN_TYPE: U256 = U256::from_limbs([0x8000_0000 | 480, 0, 0, 0]);
const SUPPORTED_COIN_TYPES: [U256; 2] = [ETHEREUM_COIN_TYPE, WORLD_CHAIN_COIN_TYPE];

pub async fn ens_gateway_post(
	Extension(config): ConfigExt,
	Extension(db): Extension<Db>,
	body: Bytes, // Accept the raw request body as Bytes
) -> Result<Json<ENSResponse>, ENSErrorResponse> {
	// TODO: Remove these after figuring out what ENS is failing on
	let request_payload: ENSQueryPayload = match from_slice(&body) {
		Ok(payload) => payload, // Successfully parsed
		Err(_) => {
			// Return an error response if JSON parsing fails
			return Err(ENSErrorResponse::new("Failed to parse JSON payload."));
		},
	};
	process_ens_request(config, db, request_payload).await
}

pub async fn ens_gateway_get(
	Extension(config): ConfigExt,
	Extension(db): Extension<Db>,
	Path((sender, data)): Path<(String, String)>,
) -> Result<Json<ENSResponse>, ENSErrorResponse> {
	let sender_address = crate::types::Address(
		Address::from_str(&sender).map_err(|_| ENSErrorResponse::new("Invalid sender address."))?,
	);

	let request_payload = ENSQueryPayload {
		sender: sender_address,
		data,
	};

	process_ens_request(config, db, request_payload).await
}

async fn process_ens_request(
	config: Arc<Config>,
	db: Db,
	request_payload: ENSQueryPayload,
) -> Result<Json<ENSResponse>, ENSErrorResponse> {
	let (req_data, name, method) = decode_payload(&request_payload)
		.map_err(|_| ENSErrorResponse::new("Failed to decode payload."))?;

	let username = name
		.strip_suffix(&format!(".{}", config.ens_domain))
		.ok_or_else(|| ENSErrorResponse::new("Name not found."))?;

	let record = sqlx::query_as!(Name, "SELECT * FROM names WHERE username = $1", username)
		.fetch_one(&db.read_only)
		.instrument(info_span!("ens_gateway_query_name", username = username))
		.await
		.map_err(|_| ENSErrorResponse::new("Name not found."))?;

	let result: Vec<u8> = match method {
		Method::Text(node, key) => {
			if node != namehash(&name) {
				return Err(ENSErrorResponse::new("Invalid node hash provided."));
			}

			match key.as_str() {
				"avatar" => {
					let Some(avatar_url) = record.profile_picture_url else {
						return Err(ENSErrorResponse::new(&format!("Record not found: {key}")));
					};

					(avatar_url).abi_encode()
				},
				// hack to hide etherscan error
				"email" => "".to_string().abi_encode(),
				"url" => "".to_string().abi_encode(),

				// Support for other might be implemented in the future.
				_ => return Err(ENSErrorResponse::new(&format!("Record not found: {key}"))),
			}
		},
		Method::Addr(node) => {
			if node != namehash(&name) {
				return Err(ENSErrorResponse::new("Invalid node hash provided."));
			}

			(Address::parse_checksummed(record.address, None).unwrap()).abi_encode()
		},
		Method::AddrMultichain(node, coin_type) => {
			if node != namehash(&name) {
				return Err(ENSErrorResponse::new("Invalid node hash provided."));
			}

			let address = Address::parse_checksummed(record.address, None).unwrap();
			encode_multichain_addr(address, coin_type)
		},
		Method::Name => {
			return Err(ENSErrorResponse::new("Not implemented."));
		},
		_ => ().abi_encode(),
	};

	sign_response(config, result, &req_data, request_payload.sender)
		.await
		.map(|data| Json(ENSResponse { data }))
		.map_err(|_| ENSErrorResponse::new("Failed to sign response."))
}

/// ENSIP-9 `addr(bytes32,uint256)` returns `bytes`, where empty bytes mean "no address for this coin type".
fn encode_multichain_addr(address: Address, coin_type: U256) -> Vec<u8> {
	if SUPPORTED_COIN_TYPES.contains(&coin_type) {
		AbiBytes::copy_from_slice(address.as_slice()).abi_encode()
	} else {
		AbiBytes::new().abi_encode()
	}
}

pub fn docs(op: aide::transform::TransformOperation) -> aide::transform::TransformOperation {
	op.description("CCIP Read Gateway powering the ENS integration.")
}

fn decode_payload(payload: &ENSQueryPayload) -> Result<(Vec<u8>, String, Method), anyhow::Error> {
	let stripped = payload
		.data
		.strip_prefix("0x")
		.ok_or_else(|| anyhow::anyhow!("payload data must start with 0x"))?;
	let data = stripped.strip_suffix(".json").unwrap_or(stripped);
	let req_data = hex::decode(data)?;
	let decoded_req = ResolveRequest::abi_decode(&req_data, true)?;

	Ok((
		req_data,
		decoded_req.parse_name()?,
		decoded_req.parse_method()?,
	))
}

async fn sign_response(
	config: Arc<Config>,
	response: Vec<u8>,
	request_data: &[u8],
	sender: crate::types::Address,
) -> Result<String, anyhow::Error> {
	let expires_at = Utc::now()
		.checked_add_signed(TimeDelta::hours(1))
		.unwrap()
		.timestamp();

	let signer = PrivateKeySigner::from_str(&config.private_key).unwrap();

	let data: Vec<u8> = (
		[0x19u8, 0x00u8],
		sender.0,
		U64::from(expires_at).to_be_bytes_vec(),
		keccak256(request_data).to_vec(),
		keccak256(&response).to_vec(),
	)
		.abi_encode_packed();

	let signature: Signature = signer.sign_hash(&keccak256(data)).await?;

	Ok(format!(
		"0x{}",
		hex::encode((response, expires_at, signature.as_bytes().to_vec()).abi_encode_params())
	))
}

#[cfg(test)]
mod tests {
	use alloy::primitives::address;

	use super::*;

	const ADDRESS: Address = address!("0x1111111111111111111111111111111111111111");

	#[test]
	fn supported_coin_types_return_the_address_as_bytes() {
		for coin_type in SUPPORTED_COIN_TYPES {
			let expected = AbiBytes::copy_from_slice(ADDRESS.as_slice()).abi_encode();

			assert_eq!(encode_multichain_addr(ADDRESS, coin_type), expected);
		}
	}

	#[test]
	fn supported_coin_type_encoding_is_dynamic_bytes_not_a_padded_address() {
		let encoded = encode_multichain_addr(ADDRESS, ETHEREUM_COIN_TYPE);

		assert_eq!(encoded.len(), 96);
		assert_ne!(encoded, ADDRESS.abi_encode());
	}

	#[test]
	fn unsupported_coin_types_return_empty_bytes() {
		for coin_type in [U256::ZERO, U256::from(2), U256::from(501), U256::MAX] {
			assert_eq!(
				encode_multichain_addr(ADDRESS, coin_type),
				AbiBytes::new().abi_encode()
			);
		}
	}
}
