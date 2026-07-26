#[derive(Debug, Clone, Copy)]
struct MapBackdrop {
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    light: bool,
}

impl shader::Program<Message> for MapBackdrop {
    type State = ();
    type Primitive = MapPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: mouse::Cursor,
        bounds: Rectangle,
    ) -> Self::Primitive {
        let local = Rectangle::with_size(bounds.size());
        let rects = wrapped_map_rects_for(local, self.zoom, self.pan_x, self.pan_y);
        let mut transforms = [[0.0; 4]; 3];
        for (target, rect) in transforms.iter_mut().zip(rects.iter()) {
            *target = [
                rect.width / MAP_WIDTH,
                bounds.x + rect.x,
                bounds.y + rect.y,
                0.0,
            ];
        }
        MapPrimitive {
            light: self.light,
            transforms,
            instances: rects.len() as u32,
        }
    }
}

#[derive(Debug)]
struct MapPrimitive {
    light: bool,
    transforms: [[f32; 4]; 3],
    instances: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MapUniforms {
    viewport: [f32; 2],
    _padding: [f32; 2],
    transforms: [[f32; 4]; 3],
}

#[derive(Debug)]
struct MapPipeline {
    pipeline: shader::wgpu::RenderPipeline,
    bind_group: shader::wgpu::BindGroup,
    uniform_buffer: shader::wgpu::Buffer,
    vertex_buffer: shader::wgpu::Buffer,
    index_buffer: shader::wgpu::Buffer,
    index_count: u32,
    light: bool,
}

impl MapPipeline {
    fn new(
        device: &shader::wgpu::Device,
        format: shader::wgpu::TextureFormat,
        light: bool,
    ) -> Self {
        use shader::wgpu::util::DeviceExt as _;

        let bind_group_layout =
            device.create_bind_group_layout(&shader::wgpu::BindGroupLayoutDescriptor {
                label: Some("av33.map.bind-group-layout"),
                entries: &[shader::wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: shader::wgpu::ShaderStages::VERTEX,
                    ty: shader::wgpu::BindingType::Buffer {
                        ty: shader::wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let uniform_buffer = device.create_buffer(&shader::wgpu::BufferDescriptor {
            label: Some("av33.map.uniforms"),
            size: std::mem::size_of::<MapUniforms>() as u64,
            usage: shader::wgpu::BufferUsages::UNIFORM | shader::wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&shader::wgpu::BindGroupDescriptor {
            label: Some("av33.map.bind-group"),
            layout: &bind_group_layout,
            entries: &[shader::wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        let shader = device.create_shader_module(shader::wgpu::ShaderModuleDescriptor {
            label: Some("av33.map.shader"),
            source: shader::wgpu::ShaderSource::Wgsl(MAP_SHADER.into()),
        });
        let pipeline_layout =
            device.create_pipeline_layout(&shader::wgpu::PipelineLayoutDescriptor {
                label: Some("av33.map.pipeline-layout"),
                bind_group_layouts: &[&bind_group_layout],
                push_constant_ranges: &[],
            });
        let pipeline = device.create_render_pipeline(&shader::wgpu::RenderPipelineDescriptor {
            label: Some("av33.map.pipeline"),
            layout: Some(&pipeline_layout),
            vertex: shader::wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[shader::wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<graphics_mesh::SolidVertex2D>() as u64,
                    step_mode: shader::wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        shader::wgpu::VertexAttribute {
                            format: shader::wgpu::VertexFormat::Float32x2,
                            offset: 0,
                            shader_location: 0,
                        },
                        shader::wgpu::VertexAttribute {
                            format: shader::wgpu::VertexFormat::Float32x4,
                            offset: 8,
                            shader_location: 1,
                        },
                    ],
                }],
            },
            fragment: Some(shader::wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(shader::wgpu::ColorTargetState {
                    format,
                    blend: Some(shader::wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: shader::wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: shader::wgpu::PrimitiveState {
                topology: shader::wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: shader::wgpu::MultisampleState::default(),
            multiview: None,
        });
        let geometry = map_cpu_geometry(light);
        let vertex_buffer = device.create_buffer_init(&shader::wgpu::util::BufferInitDescriptor {
            label: Some("av33.map.vertices"),
            contents: bytemuck::cast_slice(&geometry.vertices),
            usage: shader::wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&shader::wgpu::util::BufferInitDescriptor {
            label: Some("av33.map.indices"),
            contents: bytemuck::cast_slice(&geometry.indices),
            usage: shader::wgpu::BufferUsages::INDEX,
        });
        Self {
            pipeline,
            bind_group,
            uniform_buffer,
            vertex_buffer,
            index_buffer,
            index_count: geometry.indices.len() as u32,
            light,
        }
    }

    fn set_geometry(&mut self, device: &shader::wgpu::Device, light: bool) {
        use shader::wgpu::util::DeviceExt as _;

        let geometry = map_cpu_geometry(light);
        self.vertex_buffer = device.create_buffer_init(&shader::wgpu::util::BufferInitDescriptor {
            label: Some("av33.map.vertices"),
            contents: bytemuck::cast_slice(&geometry.vertices),
            usage: shader::wgpu::BufferUsages::VERTEX,
        });
        self.index_buffer = device.create_buffer_init(&shader::wgpu::util::BufferInitDescriptor {
            label: Some("av33.map.indices"),
            contents: bytemuck::cast_slice(&geometry.indices),
            usage: shader::wgpu::BufferUsages::INDEX,
        });
        self.index_count = geometry.indices.len() as u32;
        self.light = light;
    }
}

impl shader::Primitive for MapPrimitive {
    fn prepare(
        &self,
        device: &shader::wgpu::Device,
        queue: &shader::wgpu::Queue,
        format: shader::wgpu::TextureFormat,
        storage: &mut shader::Storage,
        _bounds: &Rectangle,
        viewport: &shader::Viewport,
    ) {
        if !storage.has::<MapPipeline>() {
            storage.store(MapPipeline::new(device, format, self.light));
        }
        let pipeline = storage
            .get_mut::<MapPipeline>()
            .expect("map pipeline must exist");
        if pipeline.light != self.light {
            pipeline.set_geometry(device, self.light);
        }
        let viewport = viewport.logical_size();
        let uniforms = MapUniforms {
            viewport: [viewport.width, viewport.height],
            _padding: [0.0; 2],
            transforms: self.transforms,
        };
        queue.write_buffer(&pipeline.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
    }

    fn render(
        &self,
        encoder: &mut shader::wgpu::CommandEncoder,
        storage: &shader::Storage,
        target: &shader::wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        if self.instances == 0 || clip_bounds.width == 0 || clip_bounds.height == 0 {
            return;
        }
        let Some(pipeline) = storage.get::<MapPipeline>() else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&shader::wgpu::RenderPassDescriptor {
            label: Some("av33.map.render-pass"),
            color_attachments: &[Some(shader::wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: shader::wgpu::Operations {
                    load: shader::wgpu::LoadOp::Load,
                    store: shader::wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_scissor_rect(
            clip_bounds.x,
            clip_bounds.y,
            clip_bounds.width,
            clip_bounds.height,
        );
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &pipeline.bind_group, &[]);
        pass.set_vertex_buffer(0, pipeline.vertex_buffer.slice(..));
        pass.set_index_buffer(
            pipeline.index_buffer.slice(..),
            shader::wgpu::IndexFormat::Uint32,
        );
        pass.draw_indexed(0..pipeline.index_count, 0, 0..self.instances);
    }
}

const MAP_SHADER: &str = r#"
struct Uniforms {
    viewport: vec2<f32>,
    padding: vec2<f32>,
    transforms: array<vec4<f32>, 3>,
};

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
    @builtin(instance_index) instance: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    let transform = uniforms.transforms[input.instance];
    let pixel = input.position * transform.x + transform.yz;
    var output: VertexOutput;
    output.position = vec4<f32>(
        pixel.x / uniforms.viewport.x * 2.0 - 1.0,
        1.0 - pixel.y / uniforms.viewport.y * 2.0,
        0.0,
        1.0
    );
    output.color = input.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
"#;

#[derive(Debug)]
struct MapCpuGeometry {
    vertices: Vec<graphics_mesh::SolidVertex2D>,
    indices: Vec<u32>,
}

fn map_cpu_geometry(light: bool) -> &'static MapCpuGeometry {
    static LIGHT: OnceLock<MapCpuGeometry> = OnceLock::new();
    static DARK: OnceLock<MapCpuGeometry> = OnceLock::new();
    let slot = if light { &LIGHT } else { &DARK };
    slot.get_or_init(|| build_map_cpu_geometry(light))
}

struct SolidVertexBuilder(graphics_color::Packed);

impl lyon::tessellation::FillVertexConstructor<graphics_mesh::SolidVertex2D>
    for SolidVertexBuilder
{
    fn new_vertex(
        &mut self,
        vertex: lyon::tessellation::FillVertex<'_>,
    ) -> graphics_mesh::SolidVertex2D {
        let position = vertex.position();
        graphics_mesh::SolidVertex2D {
            position: [position.x, position.y],
            color: self.0,
        }
    }
}

impl lyon::tessellation::StrokeVertexConstructor<graphics_mesh::SolidVertex2D>
    for SolidVertexBuilder
{
    fn new_vertex(
        &mut self,
        vertex: lyon::tessellation::StrokeVertex<'_, '_>,
    ) -> graphics_mesh::SolidVertex2D {
        let position = vertex.position();
        graphics_mesh::SolidVertex2D {
            position: [position.x, position.y],
            color: self.0,
        }
    }
}

fn tessellate_nautical_placement(
    placement: &NauticalPlacement,
    glyphs: &[NauticalGlyph],
    fills: &mut lyon::tessellation::FillTessellator,
    strokes: &mut lyon::tessellation::StrokeTessellator,
    buffers: &mut lyon::tessellation::VertexBuffers<graphics_mesh::SolidVertex2D, u32>,
    ink: Color,
) {
    use lyon::tessellation::{BuffersBuilder, FillOptions, FillRule, StrokeOptions};

    let Some(glyph) = glyphs.get(placement.glyph) else {
        return;
    };
    let Some((source_width, source_height)) = NAUTICAL_SIZES.get(placement.glyph) else {
        return;
    };
    let scale = placement.width / source_width.max(1.0);
    let ink = if matches!(placement.glyph, 0 | 7 | 8 | 9) {
        Color::from_rgb8(92, 74, 48)
    } else {
        ink
    };
    let height = source_height * scale;
    let x = placement.x - placement.width / 2.0;
    let y = placement.y - height / 2.0;
    for source in &glyph.paths {
        let path = lyon_path_from_tiny_scaled(&source.path, x, y, scale, scale);
        if let Some(opacity) = source.fill_opacity {
            let color = Color {
                a: placement.opacity * opacity,
                ..ink
            };
            fills
                .tessellate_path(
                    &path,
                    &FillOptions::default().with_fill_rule(if source.even_odd {
                        FillRule::EvenOdd
                    } else {
                        FillRule::NonZero
                    }),
                    &mut BuffersBuilder::new(
                        buffers,
                        SolidVertexBuilder(graphics_color::pack(color)),
                    ),
                )
                .expect("nautical fill must tessellate");
        }
        if let Some(opacity) = source.stroke_opacity {
            let color = Color {
                a: placement.opacity * opacity,
                ..ink
            };
            strokes
                .tessellate_path(
                    &path,
                    &StrokeOptions::default().with_line_width(source.stroke_width * scale),
                    &mut BuffersBuilder::new(
                        buffers,
                        SolidVertexBuilder(graphics_color::pack(color)),
                    ),
                )
                .expect("nautical stroke must tessellate");
        }
    }
}

fn build_map_cpu_geometry(light: bool) -> MapCpuGeometry {
    use lyon::tessellation::{
        BuffersBuilder, FillOptions, FillRule, FillTessellator, StrokeOptions, StrokeTessellator,
        VertexBuffers,
    };

    let (land, border, fiber, ink) = if light {
        (
            Color::from_rgb8(205, 180, 119),
            Color::from_rgb8(68, 57, 40),
            Color::from_rgba8(72, 56, 31, 0.11),
            Color::from_rgb8(45, 42, 34),
        )
    } else {
        (
            Color::from_rgb8(190, 161, 98),
            Color::from_rgb8(55, 47, 35),
            Color::from_rgba8(72, 56, 31, 0.11),
            Color::from_rgb8(45, 42, 34),
        )
    };
    let countries = extract_country_paths(INDEX_HTML);
    let glyphs = load_nautical_glyphs();
    let mut buffers: VertexBuffers<graphics_mesh::SolidVertex2D, u32> = VertexBuffers::new();
    let mut fills = FillTessellator::new();
    let mut strokes = StrokeTessellator::new();

    // Waves cover the chart uniformly, then opaque land masks them out.
    for placement in ocean_wave_placements() {
        tessellate_nautical_placement(
            &placement,
            &glyphs,
            &mut fills,
            &mut strokes,
            &mut buffers,
            ink,
        );
    }

    for country in &countries {
        let path = lyon_path_from_tiny_scaled(&country.path, 0.0, 0.0, 1.0, 1.0);
        fills
            .tessellate_path(
                &path,
                &FillOptions::default().with_fill_rule(FillRule::EvenOdd),
                &mut BuffersBuilder::new(
                    &mut buffers,
                    SolidVertexBuilder(graphics_color::pack(land)),
                ),
            )
            .expect("country fill must tessellate");
    }

    for index in 0..190_u32 {
        let x = ((index * 73 + 19) % 997) as f32;
        let y = ((index * 47 + 31) % 421) as f32;
        let length = 3.0 + ((index * 17) % 9) as f32;
        let dy = (index % 3) as f32 - 1.0;
        let mut builder = lyon::path::Path::builder();
        builder.begin(lyon::math::point(x, y));
        builder.line_to(lyon::math::point(x + length, y + dy));
        builder.end(false);
        strokes
            .tessellate_path(
                &builder.build(),
                &StrokeOptions::default().with_line_width(0.42),
                &mut BuffersBuilder::new(
                    &mut buffers,
                    SolidVertexBuilder(graphics_color::pack(fiber)),
                ),
            )
            .expect("paper fiber must tessellate");
    }

    for country in &countries {
        let path = lyon_path_from_tiny_scaled(&country.path, 0.0, 0.0, 1.0, 1.0);
        strokes
            .tessellate_path(
                &path,
                &StrokeOptions::default().with_line_width(0.58),
                &mut BuffersBuilder::new(
                    &mut buffers,
                    SolidVertexBuilder(graphics_color::pack(border)),
                ),
            )
            .expect("country border must tessellate");
    }

    for placement in NAUTICAL_PLACEMENTS.iter().take(NAUTICAL_FEATURE_COUNT) {
        if nautical_placement_is_open_water(placement, &countries) {
            tessellate_nautical_placement(
                placement,
                &glyphs,
                &mut fills,
                &mut strokes,
                &mut buffers,
                ink,
            );
        }
    }

    MapCpuGeometry {
        vertices: buffers.vertices,
        indices: buffers.indices,
    }
}

fn lyon_path_from_tiny_scaled(
    source: &TinyPath,
    x: f32,
    y: f32,
    scale_x: f32,
    scale_y: f32,
) -> lyon::path::Path {
    let point = |source: tiny_skia::Point| {
        lyon::math::point(x + source.x * scale_x, y + source.y * scale_y)
    };
    let mut builder = lyon::path::Path::builder().with_svg();
    for segment in source.segments() {
        match segment {
            PathSegment::MoveTo(source) => {
                builder.move_to(point(source));
            }
            PathSegment::LineTo(source) => {
                builder.line_to(point(source));
            }
            PathSegment::QuadTo(control, source) => {
                builder.quadratic_bezier_to(point(control), point(source));
            }
            PathSegment::CubicTo(control_a, control_b, source) => {
                builder.cubic_bezier_to(point(control_a), point(control_b), point(source));
            }
            PathSegment::Close => {
                builder.close();
            }
        }
    }
    builder.build()
}
