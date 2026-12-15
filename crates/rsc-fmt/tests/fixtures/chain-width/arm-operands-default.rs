fn report() {
    while active {
        match kind {
            SummaryKind::PathWithoutMatch | SummaryKind::QuietWithoutMatch => self.match_count == 0,
            ContextMode::Limited(ContextModeLimited { ref mut before, .. }) => {
                *before = Some(lines)
            }
            SummaryKind::Count => self.match_count == 0,
        }
        if enabled {
            match block {
                Block::ExcerptBoundary { .. } | Block::Custom(_) | Block::Spacer { .. } => continue,
                Block::Text => break,
            }
        }
    }
}
