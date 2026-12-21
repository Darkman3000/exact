    if let Some(dir) = std::env::var_os("EXACT_RECORD_LIST_CASES") {
        let test = std::thread::current();
        let path = std::path::PathBuf::from(dir).join(test.name().unwrap());
        let file = std::fs::File::create_new(path).unwrap();
        serde_json::to_writer(file, &(worker, case, contract, fixture)).unwrap();
        return tempfile::tempdir().unwrap();
    }
