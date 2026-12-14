fn update() {
    let message = Event::new(
        32,
        window,
        atom,
        [
            pointer.root_x as u32,
            pointer.root_y as u32,
            flag,
            0, // left button
            0,
        ],
    );
    let message = Event::new(32, window, atom, [x, y, flag, 0, 0]);
}
