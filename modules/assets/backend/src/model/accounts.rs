//! Accounts of the module that are not the accounts of a class of assets ([`super::groups`]),
//! Інструкція до Плану рахунків (наказ Мінфіну від 30.11.1999 № 291).

use engine::acc;

use super::groups::AssetAccount;

/// Account of non-current assets held for sale (П(С)БО 27, Наказ 291): 286 «Необоротні активи
/// та групи вибуття, утримувані для продажу».
pub const HELD_ACCOUNT: AssetAccount = acc::ASSETS_HELD_FOR_SALE;

/// Account codes that collect accumulated depreciation of all classes: 13 «Знос (амортизація)
/// необоротних активів».
pub const DEPRECIATION_ROOT: AssetAccount = acc::DEPRECIATION;
