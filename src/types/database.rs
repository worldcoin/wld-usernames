use sqlx::prelude::FromRow;

/// A registered username.
#[derive(Debug, FromRow)]
pub struct Name {
	/// Check-summed address of the owner.
	pub address: String,
	/// World App username of the owner.
	pub username: String,
	/// URL of the owner's profile picture.
	pub profile_picture_url: Option<String>,
	/// URL of the owner's minimized profile picture.
	pub minimized_profile_picture_url: Option<String>,
	/// The nullifier hash of the proof that was used to register this name.
	pub nullifier_hash: String,
	/// The verification level of the proof that was used to register this name.
	pub verification_level: String,
	/// The time at which this name was registered.
	pub created_at: chrono::NaiveDateTime,
	/// The time at which this name was last updated.
	pub updated_at: chrono::NaiveDateTime,
}

#[allow(dead_code)]
#[derive(Debug, FromRow)]
pub struct MovedRecord {
	pub old_username: String,
	pub new_username: String,
}
#[derive(Debug, sqlx::FromRow)] // Add other derives as needed like Debug, Clone, etc.
pub struct NameSearch {
	pub username: String,
	pub address: String,
	pub profile_picture_url: Option<String>,
	pub minimized_profile_picture_url: Option<String>,
}
