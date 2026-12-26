use super::*;

/// [`Fake`] with CloudKit's limits of one request: 400 records and 2 MB.
#[derive(Clone)]
struct Limited(Fake);

impl Store for Limited {
    fn ready(&self) -> bool {
        self.0.ready()
    }

    fn query(&self, priority: Priority, kind: &str, keys: &[&str]) -> Result<Vec<Found>, Error> {
        self.0.query(priority, kind, keys)
    }

    fn lookup(&self, priority: Priority, names: &[String], keys: &[&str]) -> Result<Vec<Found>, Error> {
        self.0.lookup(priority, names, keys)
    }

    fn save_all(&self, priority: Priority, records: &[Save]) -> Result<(), Error> {
        let bytes: usize = (records.iter())
            .flat_map(|(_, _, fields)| fields)
            .filter_map(|(_, value)| value.text())
            .map(str::len)
            .sum();
        if records.len() > 400 || bytes > 2_000_000 {
            return Err(Error::Failed("limit exceeded".into()));
        }
        self.0.save_all(priority, records)
    }

    fn delete_all(&self, priority: Priority, names: &[String]) -> Result<(), Error> {
        self.0.delete_all(priority, names)
    }

    fn takes_assets(&self) -> bool {
        self.0.takes_assets()
    }
}

#[test]
fn many_long_threads_are_written_within_cloudkits_limits_of_a_request() {
    let hub = Server::new();
    let store = Limited(Fake::ready());
    let (answers, _wakes) = mpsc::channel();
    let mut bridge = Bridge::new(store.clone(), identity(Device::Mac), answers);
    let agents: Vec<_> = (1..=12)
        .map(|id| {
            let mut agent = agent(id, "claude", "/w/app", None, "Long");
            agent.thread.apply(ide_thread::Update::Put {
                lane: ide_thread::Lane::Main,
                key: None,
                at: std::time::SystemTime::now(),
                entry: ide_thread::EntryKind::AgentMessage(ide_thread::AgentMessage {
                    markdown: "some words ".repeat(20_000).into(),
                    streaming: false,
                }),
            });
            agent
        })
        .collect();
    bridge
        .write_threads(&hub, &agents, &viewers::Want::All)
        .expect("split into requests");
    assert_eq!(store.0.saved(THREAD_TYPE).len(), 12);
}
