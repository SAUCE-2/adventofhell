mod hell;
mod punishment;
mod status;

use crate::app::{Data, Error};

pub fn all() -> Vec<poise::Command<Data, Error>> {
    vec![hell::hell(), punishment::punishment(), status::status()]
}
