// Copyright 2026 Seungjin Kim
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// http://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or http://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use anyhow::Result;
use wasip3::http::client;
use wasip3::http::types::{Headers, Method, Request, Response, Scheme};
use wasip3::{wit_future, wit_stream};

pub async fn http_request(
    method: Method,
    url: &str,
    mut headers: Vec<(String, Vec<u8>)>,
    body: Option<Vec<u8>>,
) -> Result<Vec<u8>> {
    let parsed_url = url::Url::parse(url)?;
    let scheme = match parsed_url.scheme() {
        "http" => Scheme::Http,
        "https" => Scheme::Https,
        _ => Scheme::Other(parsed_url.scheme().to_string()),
    };

    if let Some(body) = &body {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        {
            headers.push((
                "Content-Length".to_string(),
                body.len().to_string().into_bytes(),
            ));
        }
    }
    let request_headers = Headers::from_list(&headers)
        .map_err(|e| anyhow::anyhow!("failed to build headers: {:?}", e))?;

    let (mut contents_tx, contents_rx) = wit_stream::new();
    let (trailers_tx, trailers_rx) = wit_future::new(|| Ok(None));
    let (request, transmit) =
        Request::new(request_headers, Some(contents_rx), trailers_rx, None);

    request
        .set_method(&method)
        .map_err(|_| anyhow::anyhow!("failed to set method"))?;
    request
        .set_scheme(Some(&scheme))
        .map_err(|_| anyhow::anyhow!("failed to set scheme"))?;
    let host = parsed_url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("URL has no host"))?;
    let authority = match parsed_url.port() {
        Some(port) => format!("{}:{}", host, port),
        None => host.to_string(),
    };
    request
        .set_authority(Some(&authority))
        .map_err(|_| anyhow::anyhow!("failed to set authority"))?;

    let path = parsed_url.path();
    let path_with_query = match parsed_url.query() {
        Some(query) => format!("{}?{}", path, query),
        None => path.to_string(),
    };
    request
        .set_path_with_query(Some(&path_with_query))
        .map_err(|_| anyhow::anyhow!("failed to set path"))?;

    let write_body = async move {
        if let Some(body) = body {
            let remaining = contents_tx.write_all(body).await;
            if !remaining.is_empty() {
                return Err(anyhow::anyhow!("failed to write request body"));
            }
        }
        drop(contents_tx);
        let _ = trailers_tx.write(Ok(None)).await;
        Ok::<(), anyhow::Error>(())
    };
    let send_request = async move {
        let response = client::send(request)
            .await
            .map_err(|e| anyhow::anyhow!("failed to send request: {:?}", e))?;
        let status = response.get_status_code();
        let (_, result_rx) = wit_future::new(|| Ok(()));
        let (body_rx, trailers_rx) =
            Response::consume_body(response, result_rx);
        let response_body = body_rx.collect().await;
        let _ = trailers_rx
            .await
            .map_err(|e| anyhow::anyhow!("failed to read body: {:?}", e))?;
        Ok::<_, anyhow::Error>((status, response_body))
    };
    let await_transmit = async {
        transmit
            .await
            .map_err(|e| anyhow::anyhow!("failed to transmit request: {:?}", e))
    };

    let (send_result, transmit_result, write_result) =
        futures::join!(send_request, await_transmit, write_body);
    transmit_result?;
    write_result?;

    let (status, response_body) = send_result?;
    if !(200..300).contains(&status) {
        return Err(anyhow::anyhow!(
            "HTTP status {}: {}",
            status,
            String::from_utf8_lossy(&response_body)
        ));
    }
    Ok(response_body)
}
