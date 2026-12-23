use laravel::pagination::Paginator;
use laravel::prelude::*;

/// Where to go from a page past the last one: a list may get shorter while someone looks at its end.
pub fn back_to_last<T>(page: &Paginator<T>) -> Option<Redirect> {
    (page.current_page() > page.last_page()).then(|| Redirect::to(page.url(page.last_page())))
}
