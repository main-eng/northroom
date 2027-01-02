# gpui_wgpu: Zed's Linux renderer, with two bugs fixed

This folder is Zed's `crates/gpui_wgpu` at 125ca8672e928b19a62c2e4b761fb29fe2a34ae3 with two
changes: two lines of `CosmicTextSystemState::render_glyph_image` in `src/cosmic_text_system.rs`,
and the order of the backends in `WgpuContext::sort_adapters` in `src/wgpu_context.rs`. The manifest
has its `workspace = true` entries written out. Nothing else differs (`diff -r` against that rev's
`crates/gpui_wgpu/src` shows only these lines). It is kept here and not proposed to Zed, at the
owner's request.

## Glyphs at the subpixel offset GPUI asks for

`Window::paint_glyph` scales a glyph's origin to device pixels before it quantizes it, so
`RenderGlyphParams::subpixel_variant` is a fraction of a _device_ pixel. This rasterizer builds its
swash scaler at `font_size * scale_factor`, so it draws in device pixels too, yet it divided the
offset by `scale_factor` once more. At a scale of 2 every glyph is drawn half a variant short of
where its atlas tile is placed, and the four horizontal variants give two positions. At a scale of 1
the division changes nothing.

The other two rasterizers agree with the fix. DirectWrite (`gpui_windows/src/direct_write.rs`) uses
`variant / SUBPIXEL_VARIANTS` as it stands. Core Text (`gpui_apple/src/text_system.rs`) does divide
by the scale, but only after scaling its drawing context by the same factor.

```diff
         let subpixel_offset = Vector::new(
-            params.subpixel_variant.x as f32 / SUBPIXEL_VARIANTS_X as f32 / params.scale_factor,
-            params.subpixel_variant.y as f32 / SUBPIXEL_VARIANTS_Y as f32 / params.scale_factor,
+            params.subpixel_variant.x as f32 / SUBPIXEL_VARIANTS_X as f32,
+            params.subpixel_variant.y as f32 / SUBPIXEL_VARIANTS_Y as f32,
         );
```

## A window on a computer with no GPU

There Mesa draws in software, by Vulkan (lavapipe) and by OpenGL (llvmpipe), and Zed takes Vulkan.
The lavapipe of Mesa 22.3 and 23.2, which Debian 12 and Ubuntu 22.04 have, leaves the whole window
black and reports no error; Mesa 25.0's draws it. OpenGL draws it on all of them, so with no GPU it
goes first. A computer with a GPU chooses as before. Tried on 2026-12-27 on Debian 12 with only Mesa
changed, and on Ubuntu 22.04.

```diff
+            let on_cpu = info.device_type == wgpu::DeviceType::Cpu;
             let backend_priority: u8 = match info.backend {
-                wgpu::Backend::Vulkan | wgpu::Backend::Metal | wgpu::Backend::Dx12 => 0,
-                _ => 1,
+                wgpu::Backend::Vulkan | wgpu::Backend::Metal | wgpu::Backend::Dx12 => {
+                    u8::from(on_cpu)
+                }
+                _ => u8::from(!on_cpu),
             };
```

Native packages checks the window's picture on Ubuntu 22.04 and 24.04, whose runners have no GPU.

## Re-applying

When Northroom's GPUI pin (`apps/native/Cargo.toml`, `[workspace.dependencies]`) moves, first look
at the new rev's lines. If the division is gone, and Ubuntu 22.04 and Debian 12 are no longer
supported or Zed orders the backends so too, delete this folder and its `[patch]` entry. Otherwise
copy the new rev's `crates/gpui_wgpu` here, make the changes that are still needed, and write its
`workspace = true` entries out again from that rev's root `Cargo.toml`, at the versions in
`apps/native/Cargo.lock`.
