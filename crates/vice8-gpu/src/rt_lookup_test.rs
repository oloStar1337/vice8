//! Offline GPU parity and timing test. Run with --ignored --nocapture.
use super::{INSTANCES, INSTANCES_ROOT, pass};
use windows::Win32::Graphics::{
    Direct3D::D3D_FEATURE_LEVEL_12_0, Direct3D12::*, Dxgi::Common::DXGI_SAMPLE_DESC,
};

#[test]
#[ignore = "requires a hardware D3D12 adapter"]
fn instance_lookup_gpu_parity() {
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: the out parameter is valid and receives a new device.
    unsafe {
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
    }
    let device = device.unwrap();
    let mut reference = INSTANCES.to_owned();
    reference.replace_range(
        reference.find("// The extra 257").unwrap()..reference.find("while (lo < hi)").unwrap(),
        "",
    );
    let passes = [
        pass(&device, "reference", &reference, &INSTANCES_ROOT).unwrap(),
        pass(&device, "indexed", INSTANCES, &INSTANCES_ROOT).unwrap(),
    ];
    let queue_desc = D3D12_COMMAND_QUEUE_DESC {
        Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
        ..Default::default()
    };
    // SAFETY: standalone D3D12 objects created on the live host device for this test.
    let (queue, alloc, list, fence): (
        ID3D12CommandQueue,
        ID3D12CommandAllocator,
        ID3D12GraphicsCommandList,
        ID3D12Fence,
    ) = unsafe {
        let q = device.CreateCommandQueue(&queue_desc).unwrap();
        let a = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .unwrap();
        let l: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None)
            .unwrap();
        l.Close().unwrap();
        let f = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        (q, a, l, f)
    };

    let make_buf = |heap_type: D3D12_HEAP_TYPE,
                    size: u64,
                    flags: D3D12_RESOURCE_FLAGS,
                    state: D3D12_RESOURCE_STATES|
     -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: heap_type,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let mut out: Option<ID3D12Resource> = None;
        // SAFETY: valid buffer creation parameters.
        unsafe {
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut out)
                .unwrap();
        }
        out.unwrap()
    };

    // SAFETY: resources are held through completion, sized from the input arrays,
    // and only mapped in CPU-visible heaps. This test never submits game work.
    unsafe {
        let mut queries: Option<ID3D12QueryHeap> = None;
        device
            .CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2,
                    NodeMask: 0,
                },
                &mut queries,
            )
            .unwrap();
        let queries = queries.unwrap();
        let freq = queue.GetTimestampFrequency().unwrap();
        let mut tick = 0;
        for (n, step) in [
            (512usize, 256u64),
            (8192, 4096),
            (32768, 1 << 21),
            (65536, 1 << 28),
        ] {
            let count = 32768usize;
            let table: Vec<u64> = (0..n as u64)
                .flat_map(|i| [0x10000000000 + i * step, 0x899900000000 + i * 512])
                .collect();
            let mut offsets: Vec<u32> = (0..n as u32).map(|i| i * 64).collect();
            let shift = super::buckets::append(&table, &mut offsets);
            let mut input = vec![0u64; count * 8];
            let mut seed = 123u32;
            for (i, rec) in input.chunks_exact_mut(8).enumerate() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                rec[0] = i as u64;
                rec[6] = !0;
                let key = table[2 * ((seed as usize >> 8) % n)];
                rec[7] = match i % 53 {
                    0 => 0,
                    1 => key + 8,
                    2 => u64::MAX,
                    _ => key,
                };
            }
            let outsize = count * 64;
            let size = outsize + count * 4 + 4;
            let output = make_buf(
                D3D12_HEAP_TYPE_DEFAULT,
                size as u64,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            );
            let back = make_buf(
                D3D12_HEAP_TYPE_READBACK,
                (size + 32) as u64,
                D3D12_RESOURCE_FLAG_NONE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            );
            let mut uploads = Vec::new();
            let mut inputs = Vec::new();
            list.Reset(&alloc, None).unwrap();
            for (ptr, len) in [
                (input.as_ptr().cast::<u8>(), input.len() * 8),
                (table.as_ptr().cast(), table.len() * 8),
                (offsets.as_ptr().cast(), offsets.len() * 4),
                (input.as_ptr().cast(), 4),
            ] {
                let up = make_buf(
                    D3D12_HEAP_TYPE_UPLOAD,
                    len as u64,
                    D3D12_RESOURCE_FLAG_NONE,
                    D3D12_RESOURCE_STATE_GENERIC_READ,
                );
                let mut dst = std::ptr::null_mut();
                up.Map(0, None, Some(&mut dst)).unwrap();
                std::ptr::copy_nonoverlapping(ptr, dst.cast(), len);
                up.Unmap(0, None);
                let local = make_buf(
                    D3D12_HEAP_TYPE_DEFAULT,
                    len as u64,
                    D3D12_RESOURCE_FLAG_NONE,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                );
                list.CopyBufferRegion(&local, 0, &up, 0, len as u64);
                list.ResourceBarrier(&[crate::host::transition(
                    &local,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                )]);
                uploads.push(up);
                inputs.push(local);
            }
            let mut expected = None;
            let mut times = [Vec::new(), Vec::new()];
            for trial in 0..34 {
                if trial != 0 {
                    alloc.Reset().unwrap();
                    list.Reset(&alloc, None).unwrap();
                }
                let index = (trial ^ (trial >> 1)) & 1;
                let p = &passes[index];
                list.SetComputeRootSignature(&p.root);
                list.SetPipelineState(&p.pso);
                let constants = [count as u32, n as u32, 0, shift];
                list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
                for i in 0..3 {
                    list.SetComputeRootShaderResourceView(
                        i + 1,
                        inputs[i as usize].GetGPUVirtualAddress(),
                    );
                }
                let base = output.GetGPUVirtualAddress();
                list.SetComputeRootUnorderedAccessView(4, base);
                list.SetComputeRootUnorderedAccessView(5, base + size as u64 - 4);
                list.SetComputeRootUnorderedAccessView(6, base + outsize as u64);
                let uav = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
                let src = D3D12_RESOURCE_STATE_COPY_SOURCE;
                let dst = D3D12_RESOURCE_STATE_COPY_DEST;
                list.ResourceBarrier(&[crate::host::transition(&output, uav, dst)]);
                list.CopyBufferRegion(&output, size as u64 - 4, &uploads[3], 0, 4);
                list.ResourceBarrier(&[crate::host::transition(&output, dst, uav)]);
                list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                list.Dispatch(count as u32 / 64, 1, 1);
                list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                list.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &back, 0);
                list.ResourceBarrier(&[crate::host::transition(&output, uav, src)]);
                list.CopyBufferRegion(&back, 16, &output, 0, size as u64);
                list.ResourceBarrier(&[crate::host::transition(&output, src, uav)]);
                list.Close().unwrap();
                queue.ExecuteCommandLists(&[Some(windows::core::Interface::cast(&list).unwrap())]);
                tick += 1;
                queue.Signal(&fence, tick).unwrap();
                while fence.GetCompletedValue() < tick {
                    std::thread::yield_now();
                }
                assert_ne!(fence.GetCompletedValue(), u64::MAX);
                let mut r = std::ptr::null_mut();
                back.Map(0, None, Some(&mut r)).unwrap();
                let stamp = std::slice::from_raw_parts(r.cast::<u64>(), 2);
                if trial >= 6 {
                    times[index].push((stamp[1] - stamp[0]) * 1000000000 / freq);
                }
                let data = std::slice::from_raw_parts(r.cast::<u8>().add(16), size);
                assert!(
                    expected.get_or_insert_with(|| data.to_vec()).as_slice() == data,
                    "output differs n={n}"
                );
                back.Unmap(0, None);
            }
            for v in &mut times {
                v.sort_unstable();
            }
            eprintln!(
                "entries {n} shift {shift} GPU ns median baseline {} indexed {}",
                times[0][7], times[1][7]
            );
        }
    }
}
