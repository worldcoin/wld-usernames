use aide::axum::{routing::get_with, ApiRouter};

mod api;
mod docs;
mod health;
mod system;

use health::{docs as health_docs, health};

pub fn handler() -> ApiRouter {
	ApiRouter::new()
		.merge(docs::handler())
		.merge(system::handler())
		.api_route("/health", get_with(health, health_docs))
		.nest("/api", api::handler())
}

#[cfg(test)]
mod tests {
	use super::handler;
	use aide::openapi::OpenApi;
	use axum::{
		body::Body,
		http::{Request, StatusCode},
	};
	use tower::ServiceExt;

	#[tokio::test]
	async fn retired_username_routes_return_gone_and_are_omitted_from_docs() {
		let mut openapi = OpenApi::default();
		let router = handler().finish_api(&mut openapi);
		let paths = &openapi.paths.unwrap().paths;

		for path in ["/api/v1/register", "/api/v1/rename"] {
			let response = router
				.clone()
				.oneshot(Request::post(path).body(Body::empty()).unwrap())
				.await
				.unwrap();
			assert_eq!(response.status(), StatusCode::GONE, "{path}");
			assert!(!paths.contains_key(path), "{path}");
		}
	}
}
