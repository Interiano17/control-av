//! "Probar Zoom", only in the trial app: reads the participants panel and shows what the app
//! understands of it, without doing anything in Zoom.

use tokio::time::Instant;

use super::*;
use crate::platform::Participant;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ZoomReading {
    pub in_meeting: bool,
    pub participants: Vec<Participant>,
    /// How long reading the panel took, to know how it goes with many participants.
    pub milliseconds: u32,
}

impl Engine {
    pub async fn read_zoom(&self) -> Result<ZoomReading, String> {
        if !self.platform.trial {
            return Err("Esto solo existe en la versión de pruebas.".into());
        }
        let Some(zoom) = &self.platform.zoom else {
            return Err("En esta computadora la app no lee Zoom: solo lo hace en Windows.".into());
        };
        let config = self.config();
        let in_meeting = within(READ_LIMIT, zoom.in_meeting(&config)).await.map_err(|error| error.to_string())?;
        if !in_meeting {
            return Ok(ZoomReading { in_meeting, participants: vec![], milliseconds: 0 });
        }
        let start = Instant::now();
        let participants = within(READ_LIMIT, zoom.participants(&config)).await.map_err(|error| error.to_string())?;
        let milliseconds = u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX);
        Ok(ZoomReading { in_meeting, participants, milliseconds })
    }
}
