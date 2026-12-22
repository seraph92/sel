pub fn permissions(mode: u32) -> String {
    "rwxrwxrwx"
        .chars()
        .enumerate()
        .map(|(i, c)| {
            let on = mode & (0o400 >> i) != 0;
            match i {
                2 | 5 | 8 if mode & (0o4000 >> (i / 3)) != 0 => match (i, on) {
                    (8, true) => 't',
                    (8, false) => 'T',
                    (_, true) => 's',
                    _ => 'S',
                },
                _ if on => c,
                _ => '-',
            }
        })
        .collect()
}
