#import bevy_pbr::mesh_functions::{get_world_from_local, mesh_position_local_to_clip}

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) i_model_0: vec4<f32>,
    @location(4) i_model_1: vec4<f32>,
    @location(5) i_model_2: vec4<f32>,
    @location(6) i_model_3: vec4<f32>,
    @location(7) i_color: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    let instance_model = mat4x4<f32>(
        vertex.i_model_0,
        vertex.i_model_1,
        vertex.i_model_2,
        vertex.i_model_3,
    );
    let world_position = instance_model * vec4<f32>(vertex.position, 1.0);

    var out: VertexOutput;
    out.clip_position = mesh_position_local_to_clip(get_world_from_local(0u), world_position);
    out.color = vertex.i_color;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
