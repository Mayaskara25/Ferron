use anyhow::Result;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedObjectPath,
};

const DESTINATION: &str = "net.reactivated.Fprint";

const MANAGER_PATH: &str = "/net/reactivated/Fprint/Manager";

const MANAGER_INTERFACE: &str = "net.reactivated.Fprint.Manager";

const DEVICE_INTERFACE: &str = "net.reactivated.Fprint.Device";

pub struct FingerprintService {
    connection: Connection,
    device_path: OwnedObjectPath,
}

impl FingerprintService {
    pub fn new() -> Result<Self> {
        let connection = Connection::system()?;

        let manager = Proxy::new(&connection, DESTINATION, MANAGER_PATH, MANAGER_INTERFACE)?;

        let device_path: OwnedObjectPath = manager.call("GetDefaultDevice", &())?;

        Ok(Self {
            connection,
            device_path,
        })
    }
    pub fn enroll<F>(&self, username: &str, finger: &str, mut on_status: F) -> Result<()>
    where
        F: FnMut(&str, bool),
    {
        self.claim(username)?;

        let result = (|| -> Result<()> {
            let proxy = self.proxy()?;

            // Subscribe before starting enrollment.
            let mut signals = proxy.receive_signal("EnrollStatus")?;

            self.enroll_start(finger)?;

            let enrollment = (|| -> Result<()> {
                for message in &mut signals {
                    let (status, done): (String, bool) = message.body().deserialize()?;

                    on_status(&status, done);

                    if done {
                        if status == "enroll-completed" {
                            return Ok(());
                        }

                        anyhow::bail!("Fingerprint enrollment failed: {status}");
                    }
                }

                anyhow::bail!("Enrollment connection closed");
            })();

            let stop = self.enroll_stop();

            enrollment?;
            stop?;

            Ok(())
        })();

        let release = self.release();

        result?;
        release?;

        Ok(())
    }
    fn proxy(&self) -> Result<Proxy<'_>> {
        Ok(Proxy::new(
            &self.connection,
            DESTINATION,
            self.device_path.as_str(),
            DEVICE_INTERFACE,
        )?)
    }

    pub fn device_name(&self) -> Result<String> {
        Ok(self.proxy()?.get_property("name")?)
    }

    pub fn scan_type(&self) -> Result<String> {
        Ok(self.proxy()?.get_property("scan-type")?)
    }

    pub fn enrollment_stages(&self) -> Result<i32> {
        Ok(self.proxy()?.get_property("num-enroll-stages")?)
    }

    pub fn enrolled_fingers(&self, username: &str) -> Result<Vec<String>> {
        let result = self
            .proxy()?
            .call::<_, _, Vec<String>>("ListEnrolledFingers", &(username,));

        match result {
            Ok(fingers) => Ok(fingers),

            Err(zbus::Error::MethodError(name, _, _))
                if name.as_str() == "net.reactivated.Fprint.Error.NoEnrolledPrints" =>
            {
                Ok(Vec::new())
            }

            Err(error) => Err(error.into()),
        }
    }

    pub fn claim(&self, username: &str) -> Result<()> {
        self.proxy()?.call::<_, _, ()>("Claim", &(username,))?;

        Ok(())
    }

    pub fn release(&self) -> Result<()> {
        self.proxy()?.call::<_, _, ()>("Release", &())?;

        Ok(())
    }

    pub fn enroll_start(&self, finger: &str) -> Result<()> {
        self.proxy()?.call::<_, _, ()>("EnrollStart", &(finger,))?;

        Ok(())
    }

    pub fn enroll_stop(&self) -> Result<()> {
        self.proxy()?.call::<_, _, ()>("EnrollStop", &())?;

        Ok(())
    }

    pub fn delete_all(&self, username: &str) -> Result<()> {
        self.proxy()?
            .call::<_, _, ()>("DeleteEnrolledFingers", &(username,))?;

        Ok(())
    }
}
