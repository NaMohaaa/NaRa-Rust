use super::picture::Picture;
use crate::system::on_plain_thread;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::E_FAIL;
use windows::core::Result;

const LARGEST_SIDE: f64 = 512.0;

/// PNG, JPEG, BMP, GIF, WebP and whatever else this Windows can read. Large photos come out smaller.
///
/// Not on the thread that asks: up to Windows 10 the decoder calls back to where its stream was made, and a thread that is ready for shell
/// objects only hears that while it looks after its messages. The two would wait for each other forever.
pub fn decode(data: &[u8]) -> Result<Picture> {
    on_plain_thread(|| decode_here(data))
}

fn decode_here(data: &[u8]) -> Result<Picture> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(data)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    let scale = (LARGEST_SIDE / f64::from(width.max(height))).min(1.0);
    let fit = |size: u32| (f64::from(size) * scale).round_ties_even().max(1.0) as u32;
    let (mut across, mut down) = (fit(width), fit(height));
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(across)?;
    transform.SetScaledHeight(down)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .join()?
        .DetachPixelData()?;
    // A photo that a camera marked as turned has its sides the other way round.
    if decoder.OrientedPixelWidth()? != width {
        (across, down) = (down, across);
    }
    let picture = Picture::from_bytes(across as usize, down as usize, &pixels);
    picture.ok_or_else(|| E_FAIL.into())
}
