//! The noise split rock is made of (`Material::Stone`), worked out once and kept as a picture in
//! three dimensions. Working it out in the shader takes over a hundred hashes a pixel, and that
//! alone holds a phone to a few frames a second.

/// Cells of noise a side, after which it comes round again: the shader's `ROCK`.
const CELLS: usize = 16;
/// Texels a cell: enough that between them a straight line will do.
const FINE: usize = 4;
const SIDE: usize = CELLS * FINE;

/// Each texel's slope (as a share of 4, round the middle) and noise, 0 to 1.
fn texels() -> Vec<u8> {
    // Any numbers without a pattern: a linear congruential run, its high bits.
    let mut seed = 0x2F6E_2B1Du32;
    let at: Vec<f32> = (0..CELLS * CELLS * CELLS)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65535.0
        })
        .collect();
    let corner =
        |x: usize, y: usize, z: usize| at[(z % CELLS * CELLS + y % CELLS) * CELLS + x % CELLS];
    // Along one side: the cell, how far in it eases to the next, and how fast it does.
    let ease: Vec<(usize, f32, f32)> = (0..SIDE)
        .map(|i| {
            let f = ((i % FINE) as f32 + 0.5) / FINE as f32;
            (i / FINE, f * f * (3.0 - 2.0 * f), 6.0 * f * (1.0 - f))
        })
        .collect();
    let mut out = Vec::with_capacity(SIDE * SIDE * SIDE * 4);
    for &(z, wz, dz) in &ease {
        for &(y, wy, dy) in &ease {
            for &(x, wx, dx) in &ease {
                let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
                let side = |y, z| (corner(x, y, z), corner(x + 1, y, z));
                let rows = [
                    side(y, z),
                    side(y + 1, z),
                    side(y, z + 1),
                    side(y + 1, z + 1),
                ];
                let v = rows.map(|(a, b)| mix(a, b, wx));
                let s = rows.map(|(a, b)| (b - a) * dx);
                let (low, high) = (mix(v[0], v[1], wy), mix(v[2], v[3], wy));
                let slope = [
                    mix(mix(s[0], s[1], wy), mix(s[2], s[3], wy), wz),
                    mix(v[1] - v[0], v[3] - v[2], wz) * dy,
                    (high - low) * dz,
                ];
                out.extend(
                    slope.map(|s| (128.0 + s / 4.0 * 255.0).round().clamp(0.0, 255.0) as u8),
                );
                out.push((mix(low, high, wz) * 255.0).round() as u8);
            }
        }
    }
    out
}

pub(crate) fn picture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let side = SIDE as u32;
    let size = wgpu::Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: side,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("gfg_toy_rock"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        &texels(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(side * 4),
            rows_per_image: Some(side),
        },
        size,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slope_is_the_noises_own_and_it_comes_round() {
        let all = texels();
        assert_eq!(all.len(), SIDE * SIDE * SIDE * 4);
        let read = |x: usize, y: usize, z: usize, k: usize| {
            let i = (z % SIDE * SIDE + y % SIDE) * SIDE + x % SIDE;
            f32::from(all[i * 4 + k])
        };
        for i in 0..4000 {
            let (x, y, z) = (i * 7 % SIDE, i * 13 % SIDE, i * 29 % SIDE);
            // From the texel before to the one after, over the edge too, is half a cell.
            let rise = [
                read(x + 1, y, z, 3) - read(x + SIDE - 1, y, z, 3),
                read(x, y + 1, z, 3) - read(x, y + SIDE - 1, z, 3),
                read(x, y, z + 1, 3) - read(x, y, z + SIDE - 1, 3),
            ];
            for (k, rise) in rise.into_iter().enumerate() {
                let (told, seen) = ((read(x, y, z, k) - 128.0) / 255.0 * 4.0, rise / 255.0 * 2.0);
                assert!((told - seen).abs() < 0.35, "{x} {y} {z} {k}: {told} {seen}");
            }
        }
    }
}
