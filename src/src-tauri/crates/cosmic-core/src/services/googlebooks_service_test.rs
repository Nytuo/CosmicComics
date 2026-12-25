#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use crate::services::googlebooks_service::{
        get_gbapi_comics_by_id_from, search_gbapi_comics_by_name_from,
    };

    #[tokio::test]
    async fn test_get_gbapi_comics_by_id_valid() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/volumes/zyTCAlFPjgYC"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "kind": "books#volume",
                "id": "zyTCAlFPjgYC",
                "etag": "example",
                "selfLink": "https://example.test/book",
                "volumeInfo": { "title": "The Google Story" }
            })))
            .mount(&server)
            .await;
        let volume = get_gbapi_comics_by_id_from(&server.uri(), "zyTCAlFPjgYC")
            .await
            .unwrap();
        assert_eq!(volume.id, "zyTCAlFPjgYC");
        assert_eq!(volume.volume_info.title, "The Google Story");
    }

    #[tokio::test]
    async fn test_get_gbapi_comics_by_id_invalid() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/volumes/missing"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({"error": {"code": 404}})))
            .mount(&server)
            .await;
        assert!(get_gbapi_comics_by_id_from(&server.uri(), "missing")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn test_search_gbapi_comics_by_name_valid() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/volumes"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "kind": "books#volumes", "items": [{"id": "book-1"}]
            })))
            .mount(&server)
            .await;
        let result =
            search_gbapi_comics_by_name_from(&server.uri(), "The Google Story", "test-key".into())
                .await
                .unwrap();
        assert_eq!(result["kind"], "books#volumes");
        assert!(result["items"].is_array());
    }

    #[tokio::test]
    async fn test_search_gbapi_comics_by_name_empty() {
        let result =
            search_gbapi_comics_by_name_from("http://127.0.0.1:1", "", "test-key".into()).await;
        assert!(result.is_err());
    }
}
