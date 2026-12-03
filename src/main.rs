#![no_std]
#![no_main]

use defmt::*;
use embassy_executor::Spawner;
use embassy_stm32::time::Hertz;
use embassy_stm32::usart::{self, Uart};
use embassy_stm32::Config;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_sync::{blocking_mutex::raw::ThreadModeRawMutex, mutex::Mutex};
use embassy_time::Timer;
use rust_stm32g4_sunspec::modbus::UNIT_ID;
use static_cell::StaticCell;
use sunspec_models::models::{Model1, Model213};
use {defmt_rtt as _, panic_probe as _};

mod tasks;

pub(crate) struct Shared {
    common: Model1,
    meter: Model213,
    unit_id: u8,
}

//pub(crate) type SharedModels = Mutex<CriticalSectionRawMutex, Shared>;
pub(crate) type SharedModels = Mutex<ThreadModeRawMutex, Shared>;

static MODELS: StaticCell<SharedModels> = StaticCell::new();

bind_interrupts!(struct Irqs {
    LPUART1 => embassy_stm32::usart::InterruptHandler<peripherals::LPUART1>;
    DMA1_CHANNEL1 => embassy_stm32::dma::InterruptHandler<peripherals::DMA1_CH1>;
    DMA1_CHANNEL2 => embassy_stm32::dma::InterruptHandler<peripherals::DMA1_CH2>;
});

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let mut config = Config::default();
    {
        use embassy_stm32::rcc::*;
        config.rcc.hse = Some(Hse {
            freq: Hertz(24_000_000),
            mode: HseMode::Oscillator,
        });
        config.rcc.pll = Some(Pll {
            source: PllSource::HSE,
            prediv: PllPreDiv::DIV6,
            mul: PllMul::MUL85,
            divp: None,
            divq: None,
            // Main system clock at 170 MHz
            divr: Some(PllRDiv::DIV2),
        });
        config.rcc.sys = Sysclk::PLL1_R;
        config.rcc.mux.adc12sel = mux::Adcsel::SYS;
        config.rcc.ahb_pre = AHBPrescaler::DIV1;
        config.rcc.apb1_pre = APBPrescaler::DIV1;
        config.rcc.apb2_pre = APBPrescaler::DIV1;
    }

    let p: embassy_stm32::Peripherals = embassy_stm32::init(config);

    info!("Hello World!");

    let mut common = Model1::default();
    common.mn.push_str("Demo").unwrap();
    common.md.push_str("STM32G474").unwrap();
    common.sn.push_str("Demo").unwrap();
    common.da = u16::from(UNIT_ID);
    let mut meter = Model213::default();
    meter.a = 0.0;
    let models: &'static SharedModels = MODELS.init(Mutex::new(Shared {
        common,
        meter,
        unit_id: UNIT_ID,
    }));

    let mut config = usart::Config::default();
    config.baudrate = 115_200;
    config.eager_reads = Some(1);
    match Uart::new(
        p.LPUART1, p.PA3, p.PA2, p.DMA1_CH1, p.DMA1_CH2, Irqs, config,
    ) {
        Ok(lpusart) => {
            info!("LPUART1 initialized successfully");
            spawner.spawn(unwrap!(tasks::uart::uart_task(lpusart, models)));
        }
        Err(e) => error!("Failed to initialize LPUART1: {:?}", e),
    }

    let led = Output::new(p.PA5, Level::High, Speed::Low);
    spawner.spawn(unwrap!(tasks::led::adc_task(led)));

    loop {
        Timer::after_millis(1000).await;
        let mut shared = models.lock().await;
        shared.meter.a += 1.0;
        if shared.meter.a == 10.0 {
            shared.meter.va = 0.5;
        }else if shared.meter.a > 10.0 {
            shared.meter.va += 0.5;
        }
    }
}
