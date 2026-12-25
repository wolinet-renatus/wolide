pub mod lango_chat;
pub mod wolinet;

#[cfg(test)]
mod tests {
    use futures::{StreamExt, stream};
    use language_model::stream_in_background;

    #[gpui::test]
    async fn test_stream_in_background(cx: &mut gpui::TestAppContext) {
        let events = stream::iter([1, 2, 3])
            .flat_map(|event| stream::iter([event, event * 10]))
            .boxed();
        let mapped_events = stream_in_background(events, cx.background_executor.clone())
            .collect::<Vec<_>>()
            .await;

        assert_eq!(mapped_events, [1, 10, 2, 20, 3, 30]);
    }
}
