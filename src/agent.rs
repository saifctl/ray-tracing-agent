//! The agent loop: Claude writes a scene, sees a preview render, and refines it.

use anthropic::Client;
use anthropic::types::messages::{
    Base64ImageSourceMediaType, ContentBlock, EffortLevel, ImageBlockParam, MessageCreateParams,
    MessageParam, OutputConfig, StopReason, Tool, ToolResultBlockParam, ToolUseBlock,
};

use crate::render::render;
use crate::scene::Scene;

const MODEL: &str = "claude-opus-5-6";
const MAX_TURNS: usize = 10;
const PREVIEW: (usize, usize, usize) = (640, 360, 64);
const SYSTEM: &str = "You build 3D scenes for a path tracer. Turn the user's description into a \
scene, call render_scene, and look at the image you get back. Fix what does not match the \
description, such as framing, scale, lighting or overlapping objects, and render again. Stop when \
the image matches: the last scene you rendered is the final one. Then describe it in one or two \
sentences.";

/// Returns the last scene that rendered, if any.
pub async fn run(client: &Client, prompt: &str) -> anthropic::Result<Option<Scene>> {
    let tool = Tool::for_type::<Scene>("render_scene")
        .description("Render a complete scene and return a 640x360 preview image.");
    let mut params = MessageCreateParams::new(MODEL, [MessageParam::user(prompt)], 20000)
        .system(SYSTEM)
        .output_config(OutputConfig::new().effort(EffortLevel::Medium))
        .add_tool(tool);
    let mut scene = None;

    for turn in 1..=MAX_TURNS {
        eprintln!("turn {turn}: waiting for Claude");
        let mut reply = client.messages().create(&params).await?;
        // The API rejects empty text blocks in a request.
        reply.content.retain(|block| !matches!(block, ContentBlock::Text(t) if t.text.is_empty()));

        match &reply.stop_reason {
            Some(StopReason::ToolUse) => {
                let results: Vec<_> =
                    reply.tool_uses().map(|call| render_scene(call, &mut scene)).collect();
                params = params.add_message(reply).add_message(MessageParam::user(results));
            }
            Some(StopReason::EndTurn) => {
                println!("{}", reply.text());
                return Ok(scene);
            }
            // After a refusal or a cut-off a tool call can be incomplete, so run none.
            other => {
                eprintln!("stopped early: {other:?}");
                return Ok(scene);
            }
        }
    }
    eprintln!("stopped after {MAX_TURNS} turns");
    Ok(scene)
}

fn render_scene(call: &ToolUseBlock, last: &mut Option<Scene>) -> ToolResultBlockParam {
    if call.name != "render_scene" {
        return call.error_result(format!("Unknown tool: {}", call.name));
    }
    let scene = match call.parse_input::<Scene>() {
        Ok(scene) => scene,
        Err(error) => return call.error_result(error.to_string()),
    };
    if let Err(error) = scene.validate() {
        return call.error_result(error);
    }
    let (width, height, samples) = PREVIEW;
    eprintln!("rendering a preview of {} objects", scene.objects.len());
    let png = crate::encode_png(&render(&scene, width, height, samples), width, height);
    *last = Some(scene);
    call.result(vec![ImageBlockParam::from_bytes(png, Base64ImageSourceMediaType::Png)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use anthropic::transport::mock::MockHttpClient;
    use serde_json::{Value, json};

    fn reply(stop_reason: &str, content: Value) -> String {
        json!({
            "id": "msg_1", "type": "message", "role": "assistant", "model": MODEL,
            "content": content, "stop_reason": stop_reason, "stop_sequence": null,
            "usage": {"input_tokens": 1, "output_tokens": 1},
        })
        .to_string()
    }

    fn call(fov: f64) -> Value {
        json!([{"type": "tool_use", "id": "toolu_1", "name": "render_scene", "input": {
            "camera": {"position": [0, 0, 5], "look_at": [0, 0, 0], "fov": fov},
            "sky": {"horizon": [1, 1, 1], "zenith": [1, 1, 1]},
            "objects": [],
        }}])
    }

    #[tokio::test]
    async fn reports_bad_scenes_then_returns_the_rendered_one() {
        let api = MockHttpClient::new();
        api.push_json(200, reply("tool_use", call(500.0)));
        api.push_json(200, reply("tool_use", call(40.0)));
        api.push_json(200, reply("end_turn", json!([{"type": "text", "text": "Done"}])));

        let scene = run(&api.client(), "an empty sky").await.unwrap().unwrap();
        assert_eq!(scene.camera.fov, 40.0);

        let requests = api.requests();
        assert_eq!(requests.len(), 3);
        let error = &requests[1].json()["messages"][2]["content"][0];
        assert_eq!(error["is_error"], true);
        let image = &requests[2].json()["messages"][4]["content"][0]["content"][0];
        assert_eq!(image["source"]["media_type"], "image/png");
    }
}
