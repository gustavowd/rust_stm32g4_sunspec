use defmt::{error, info, warn};
use embassy_futures::select::{select, Either};
use embassy_stm32::usart::Uart;
use embassy_time::{Duration, Instant, Timer};
use heapless::Vec;
use rust_stm32g4_sunspec::modbus::process_frame;
use static_cell::StaticCell;
use sunspec_models::models::{Model, Models};

use crate::{Shared, SharedModels};

static RX_DMA: StaticCell<[u8; 512]> = StaticCell::new();

#[embassy_executor::task]
pub async fn uart_task(
    lpuart: Uart<'static, embassy_stm32::mode::Async>,
    models: &'static SharedModels,
) {
    let (mut tx, rx) = lpuart.split();
    let mut rx = rx.into_ring_buffered(RX_DMA.init([0; 512]));
    rx.start_uart();

    let mut request: Vec<u8, 256> = Vec::new();
    let mut response: Vec<u8, 256> = Vec::new();
    let mut invalid = false;
    let mut byte = [0u8; 1];

    info!("Modbus RTU server ready on LPUART1, unit 1");
    let t1_5 = Duration::from_micros(750);
    let t3_5 = Duration::from_micros(1750);
    loop {
        match rx.read(&mut byte).await {
            Ok(_) => {}
            Err(e) => {
                warn!("LPUART1 receive error: {:?}", e);
                continue;
            }
        }
        request.clear();
        if request.push(byte[0]).is_err() {
            error!("Modbus receive buffer is too small");
            continue;
        }
        let mut last_byte = Instant::now();
        loop {
            match select(Timer::at(last_byte + t3_5), rx.read(&mut byte)).await {
                Either::First(()) => break,
                Either::Second(Ok(_)) => {
                    let now = Instant::now();
                    if now.duration_since(last_byte) > t1_5 {
                        invalid = true;
                    }
                    last_byte = now;
                    if request.push(byte[0]).is_err() {
                        invalid = true;
                    }
                }
                Either::Second(Err(e)) => {
                    warn!("LPUART1 receive error: {:?}", e);
                    invalid = true;
                }
            }
        }
        if invalid {
            warn!("Discarding incomplete or oversized Modbus frame");
            invalid = false;
            continue;
        }
        let result = {
            let mut shared = models.lock().await;
            let Shared {
                common,
                meter,
                unit_id,
            } = &mut *shared;
            let mut entries: [&mut dyn Model; 2] = [common, meter];
            let mut models = Models {
                models: &mut entries,
            };
            process_frame(&request, &mut models, unit_id, &mut response)
        };
        match result {
            Ok(()) if !response.is_empty() => {
                if let Err(e) = tx.write(&response).await {
                    error!("LPUART1 transmit error: {:?}", e);
                } else if let Err(e) = tx.flush().await {
                    error!("LPUART1 flush error: {:?}", e);
                }
            }
            Ok(()) => {}
            Err(e) => warn!("Invalid Modbus frame: {:?}", defmt::Debug2Format(&e)),
        }
    }
}
