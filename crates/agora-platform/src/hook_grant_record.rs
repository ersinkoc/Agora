//! The node-private journal for one restricting SID and one launch at a time.

use std::io;

pub(crate) const MAX_BYTES: u64 = 32 * 1024;
// Version 1 ACE masks. Keep these values when adding support for a future record version.
pub(crate) const ANCESTOR_MASK: u32 = 0x0010_00a0;
pub(crate) const LEAF_MASK: u32 = 0x0012_0089;
pub(crate) type ObjectId = (u64, u128);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) sid: String,
    pub(crate) launch: u128,
    pub(crate) job_ended: bool,
    pub(crate) names: Vec<String>,
    // The root comes first, then one ID per component. The final ID is the file.
    pub(crate) objects: Vec<ObjectId>,
}

impl Record {
    pub(crate) fn encode(&self) -> io::Result<String> {
        use std::fmt::Write;
        if !valid_sid(&self.sid)
            || self.launch == 0
            || self.names.is_empty()
            || self.names.len() + 1 != self.objects.len()
            || self.names.len() > crate::MAX_TREE_DEPTH
            || self.names.iter().any(|name| {
                name.len() > 255
                    || name.contains(['\n', '\r', '\t'])
                    || !crate::portable_component(name)
            })
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let ended = if self.job_ended { "ended" } else { "pending" };
        let mut text = format!(
            "1\t{}\t{:032x}\t{ended}\t{}\t{ANCESTOR_MASK:08x}\t{LEAF_MASK:08x}\n",
            self.sid,
            self.launch,
            self.objects.len()
        );
        for (&(volume, id), name) in self
            .objects
            .iter()
            .zip(std::iter::once("").chain(self.names.iter().map(String::as_str)))
        {
            if volume != self.objects[0].0 || id == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            writeln!(text, "{volume:016x}\t{id:032x}\t{name}").map_err(io::Error::other)?;
        }
        if text.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(text)
    }

    pub(crate) fn decode(text: &str) -> io::Result<Self> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        if text.len() as u64 > MAX_BYTES {
            return Err(invalid());
        }
        let mut lines = text.lines();
        let header: Vec<_> = lines.next().ok_or_else(invalid)?.split('\t').collect();
        let ["1", sid, launch, state, count, _, _] = header.as_slice() else {
            return Err(invalid());
        };
        let job_ended = match *state {
            "pending" => false,
            "ended" => true,
            _ => return Err(invalid()),
        };
        let launch = u128::from_str_radix(launch, 16).map_err(|_| invalid())?;
        let mut objects = Vec::new();
        let mut names = Vec::new();
        for line in lines {
            let mut fields = line.split('\t');
            let (Some(volume), Some(id), Some(name), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err(invalid());
            };
            if !objects.is_empty() {
                names.push(name.to_owned());
            }
            objects.push((
                u64::from_str_radix(volume, 16).map_err(|_| invalid())?,
                u128::from_str_radix(id, 16).map_err(|_| invalid())?,
            ));
        }
        if count.parse::<usize>().ok() != Some(objects.len()) {
            return Err(invalid());
        }
        let record = Self {
            sid: (*sid).to_owned(),
            launch,
            job_ended,
            names,
            objects,
        };
        if record.encode()? != text {
            return Err(invalid());
        }
        Ok(record)
    }

    pub(crate) fn permits_cleanup(&self, objects: &[ObjectId]) -> bool {
        self.job_ended && self.objects == objects
    }
}

pub(crate) fn valid_sid(sid: &str) -> bool {
    let Some(tail) = sid.strip_prefix("S-1-5-21-") else {
        return false;
    };
    let fields: Vec<_> = tail.split('-').collect();
    fields.len() == 4
        && fields.iter().all(|field| {
            field
                .parse::<u32>()
                .is_ok_and(|value| *field == value.to_string())
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn recovery_needs_a_confirmed_job_end_and_every_original_object() {
        let mut record = Record {
            sid: "S-1-5-21-1-2-3-4".into(),
            launch: 7,
            job_ended: false,
            names: vec!["run".into(), "settings.json".into()],
            objects: vec![(3, 10), (3, 11), (3, 12)],
        };
        assert_eq!(Record::decode(&record.encode().unwrap()).unwrap(), record);
        assert!(!record.permits_cleanup(&record.objects));
        record.job_ended = true;
        assert!(record.permits_cleanup(&record.objects));
        assert!(!record.permits_cleanup(&[(3, 10), (3, 11), (3, 14)]));
        assert!(!record.permits_cleanup(&[(3, 10), (3, 14), (3, 12)]));
        assert!(!record.permits_cleanup(&[(4, 10), (4, 11), (4, 12)]));
    }

    #[test]
    fn refuses_torn_records_and_names_that_cannot_be_resolved_as_components() {
        let mut record = Record {
            sid: "S-1-5-21-1-2-3-4".into(),
            launch: 7,
            job_ended: true,
            names: vec!["settings.json".into()],
            objects: vec![(3, 10), (3, 11)],
        };
        let text = record.encode().unwrap();
        assert!(Record::decode(text.trim_end()).is_err());
        assert!(Record::decode(&text.replace("\tended", "\tunknown")).is_err());
        for name in ["..", "settings.json:other", "some/file", "settings\n.json"] {
            record.names[0] = name.into();
            assert!(record.encode().is_err());
        }
    }
}
