import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::view_transformations::position_world_to_clip;

@group(3) @binding(100) var<storage, read> states: array<vec4<f32>>;

struct AgentVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) color: vec4<f32>,
}

@vertex
fn vertex(input: AgentVertex) -> VertexOutput {
    let id = u32(input.uv.x);
    let agent = states[id];
    let flags = u32(agent.w);
    let stage = flags % 16u;
    let carrying = (flags / 16u) % 2u == 1u && stage != 11u;
    let job = (flags / 64u) % 16u;
    let encoded = u32(round(fract(agent.w) * 4096.0));
    let health = clamp(f32(encoded / 64u) / 63.0, 0.0, 1.0);
    let attacking = (encoded % 64u) >= 32u;
    let phase = f32(encoded % 32u) / 32.0;
    var position = input.position;
    if stage == 11u {
        position.y *= 0.08;
    } else if stage == 2u || stage == 8u || stage == 13u || stage == 15u {
        position.y *= 0.3 + 0.5 * abs(sin(phase * 6.283185307));
    } else if stage == 6u || stage == 9u || stage == 10u {
        position.y *= 1.65;
    } else if stage == 5u {
        position.y *= 1.25;
    } else if carrying {
        position.y *= 1.4;
    }
    let c = cos(agent.z);
    let s = sin(agent.z);
    let x = position.x * c + position.z * s;
    let z = -position.x * s + position.z * c;
    position.x = agent.x + x;
    position.z = agent.y + z;
    var output: VertexOutput;
    output.world_position = vec4(position, 1.0);
    output.position = position_world_to_clip(position);
    output.world_normal = vec3(0.0, 1.0, 0.0);
    output.uv = input.uv;
    let brightness = select(1.0, 1.6, carrying || stage == 6u);
    var job_color = vec3(0.65, 0.35, 0.12);
    if job == 1u { job_color = vec3(0.22, 0.78, 0.25); }
    if job == 2u { job_color = vec3(0.70, 0.70, 0.72); }
    if job == 3u { job_color = vec3(1.0, 0.82, 0.18); }
    if job == 4u { job_color = vec3(0.72, 0.35, 0.86); }
    if job == 5u { job_color = vec3(1.0, 0.50, 0.15); }
    if job == 6u { job_color = vec3(0.10, 0.46, 0.20); }
    if job == 7u { job_color = vec3(0.30, 0.38, 0.80); }
    if job == 8u { job_color = vec3(0.18, 0.88, 0.85); }
    if job == 9u { job_color = vec3(0.90, 0.12, 0.22); }
    let role_color = select(job_color, input.color.rgb, input.position.y > 0.4);
    output.color = vec4(min(role_color * brightness * (0.35 + 0.65 * health), vec3(1.0)), input.color.a);
    if attacking && stage != 11u {
        output.color = vec4(mix(output.color.rgb, vec3(1.0), 0.65), input.color.a);
    }
    if stage == 11u {
        output.color = vec4(0.35, 0.35, 0.35, 1.0);
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    output.instance_index = input.instance_index;
    @if(VISIBILITY_RANGE_DITHER)
    output.visibility_range_dither = 0;
    return output;
}
