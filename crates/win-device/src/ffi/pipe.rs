//! The service's end of a named pipe.

use super::security::Descriptor;
use std::{
    fs::File,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle},
};
use windows::Win32::{
    Foundation::{ERROR_PIPE_CONNECTED, HANDLE},
    Security::SECURITY_ATTRIBUTES,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
    System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    },
};
use windows_core::{HSTRING, Result};

/// Full control for the system and administrators. Users at the computer may read
/// and write, but not create more instances of the pipe.
const ACCESS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12019b;;;IU)";
const BUFFER: u32 = 4096;

/// One instance of a pipe, which serves one client at a time.
pub struct PipeServer(File);

impl PipeServer {
    /// Creates every instance at once. Fails when another program has the name.
    pub fn create(name: &str, instances: u32) -> Result<Vec<Self>> {
        let descriptor = Descriptor::parse(ACCESS)?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.get().0,
            bInheritHandle: false.into(),
        };
        let name = HSTRING::from(name);
        (0..instances)
            .map(|index| {
                let first =
                    if index == 0 { FILE_FLAG_FIRST_PIPE_INSTANCE } else { Default::default() };
                // SAFETY: The name and the attributes, with the descriptor they
                // point to, outlive the call.
                let handle = unsafe {
                    CreateNamedPipeW(
                        &name,
                        PIPE_ACCESS_DUPLEX | first,
                        PIPE_TYPE_BYTE
                            | PIPE_READMODE_BYTE
                            | PIPE_WAIT
                            | PIPE_REJECT_REMOTE_CLIENTS,
                        instances,
                        BUFFER,
                        BUFFER,
                        0,
                        Some(&attributes),
                    )
                };
                if handle.is_invalid() {
                    return Err(windows_core::Error::from_thread());
                }
                // SAFETY: The handle is new, valid and owned by nobody else.
                Ok(Self(unsafe { File::from_raw_handle(handle.0) }))
            })
            .collect()
    }

    /// Waits for a client and serves it. A client that stops half way only holds
    /// this one instance.
    pub fn serve(&mut self, talk: impl FnOnce(&File) -> io::Result<()>) -> io::Result<()> {
        let handle = HANDLE(self.0.as_raw_handle());
        // SAFETY: The handle is open, and was not opened for overlapped use.
        if let Err(e) = unsafe { ConnectNamedPipe(handle, None) }
            && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
        {
            return Err(e.into());
        }
        // Flushing waits until the client has read everything.
        let result = talk(&self.0).and_then(|()| self.0.sync_all());
        // SAFETY: As above.
        unsafe { DisconnectNamedPipe(handle) }?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        thread,
    };

    #[test]
    fn serves_one_client_after_another() {
        let name = format!(r"\\.\pipe\g7gyro-test-{}", std::process::id());
        let mut server = PipeServer::create(&name, 1).unwrap().pop().unwrap();
        assert!(PipeServer::create(&name, 1).is_err());
        let thread = thread::spawn(move || {
            for _ in 0..2 {
                server
                    .serve(|mut pipe| {
                        let mut byte = [0];
                        pipe.read_exact(&mut byte)?;
                        pipe.write_all(&[byte[0] + 1])
                    })
                    .unwrap();
            }
        });
        for value in [1, 5] {
            let mut client = loop {
                match File::options().read(true).write(true).open(&name) {
                    Ok(client) => break client,
                    Err(_) => thread::yield_now(),
                }
            };
            client.write_all(&[value]).unwrap();
            let mut answer = [0];
            client.read_exact(&mut answer).unwrap();
            assert_eq!(answer, [value + 1]);
        }
        thread.join().unwrap();
    }
}
