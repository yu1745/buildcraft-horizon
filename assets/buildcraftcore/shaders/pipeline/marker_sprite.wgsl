// A marker laser edge or an add-on's default quartz face: one atlas sprite, tinted by the quad.
fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    return pipeline_texture(input.uv) * input.color;
}
