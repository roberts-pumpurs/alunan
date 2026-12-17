pub const SOURCE: &str = include_str!("../programs/deferred-parcel.alu");

pub fn programs() -> [String; 2] {
    let reversed = SOURCE
        .replace(
            "parcel: Parcel<X, Y>, left: &mut Allocator<X>, right: &mut Allocator<Y>",
            "parcel: Parcel<X, Y>, right: &mut Allocator<Y>, left: &mut Allocator<X>",
        )
        .replace("release<X, Y>", "release<Y, X>")
        .replace(
            "defer release(move parcel, left, right);",
            "errdefer release(move parcel, right, left);",
        )
        .replace("Ok(true)", "release(move parcel, right, left); Ok(true)");
    [SOURCE.into(), reversed]
}
