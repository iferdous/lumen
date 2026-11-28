use std::error::Error;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use bytemuck::Pod;

pub type GpuResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

pub struct GpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: wgpu::AdapterInfo,
    pub adapter_limits: wgpu::Limits,
    adapter_handle: wgpu::Adapter,
    failure: Arc<Mutex<Option<String>>>,
}

impl GpuContext {
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn request() -> GpuResult<Self> {
        let descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        let instance = wgpu::Instance::new(descriptor);
        Self::request_for(&instance, None).await
    }

    pub async fn request_for(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> GpuResult<Self> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: surface,
                ..Default::default()
            })
            .await
            .map_err(|error| format!("adapter: {error}"))?;
        let limits = wgpu::Limits::default();
        #[cfg(not(target_arch = "wasm32"))]
        let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        #[cfg(target_arch = "wasm32")]
        let features = wgpu::Features::empty();
        let adapter_limits = adapter.limits();
        // Core WebGPU limits keep the shared compute pipeline portable. Report
        // adapter maxima separately from the limits enabled on this device.
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Lumen rendering device"),
                required_limits: limits,
                required_features: features,
                ..Default::default()
            })
            .await
            .map_err(|error| format!("device: {error}"))?;

        let failure = Arc::new(Mutex::new(None));
        let uncaptured = failure.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            uncaptured
                .lock()
                .unwrap()
                .get_or_insert_with(|| error.to_string());
        }));
        let lost = failure.clone();
        device.set_device_lost_callback(move |reason, message| {
            lost.lock()
                .unwrap()
                .get_or_insert_with(|| format!("device lost ({reason:?}): {message}"));
        });
        Ok(Self {
            device,
            queue,
            adapter: adapter.get_info(),
            adapter_limits,
            adapter_handle: adapter,
            failure,
        })
    }

    pub fn surface_capabilities(&self, surface: &wgpu::Surface<'_>) -> wgpu::SurfaceCapabilities {
        surface.get_capabilities(&self.adapter_handle)
    }

    pub fn check_failure(&self) -> GpuResult<()> {
        if let Some(error) = self.failure.lock().unwrap().as_deref() {
            return Err(error.to_owned().into());
        }
        Ok(())
    }

    pub(crate) fn storage_limit(&self, label: &str, bytes: u64) -> GpuResult<()> {
        let limits = self.device.limits();
        if bytes == 0
            || bytes
                > limits
                    .max_buffer_size
                    .min(limits.max_storage_buffer_binding_size)
        {
            return Err(
                format!("{label} buffer of {bytes} bytes exceeds device storage limits").into(),
            );
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn staging(&self, label: &str, bytes: u64) -> GpuResult<wgpu::Buffer> {
        if bytes == 0
            || bytes > self.device.limits().max_buffer_size
            || !bytes.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
        {
            return Err(format!("invalid staging size for {label}: {bytes}").into());
        }
        Ok(self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn read<T: Pod>(
        &self,
        staging: &wgpu::Buffer,
        latest: wgpu::SubmissionIndex,
    ) -> GpuResult<Vec<T>> {
        let (send, receive) = mpsc::sync_channel(1);
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = send.send(result);
        });
        let polled = self.device.poll(wgpu::PollType::Wait {
            submission_index: Some(latest),
            timeout: Some(Duration::from_secs(300)),
        });
        self.check_failure()?;
        polled?;
        receive.recv_timeout(Duration::from_secs(5))??;
        let mapped = slice.get_mapped_range()?;
        let data = bytemuck::try_cast_slice::<u8, T>(&mapped)
            .map(|records| records.to_vec())
            .map_err(|error| format!("readback layout: {error}"));
        drop(mapped);
        staging.unmap();
        Ok(data?)
    }
}
