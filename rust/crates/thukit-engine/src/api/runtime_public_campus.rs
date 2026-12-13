//! Runtime orchestration for public & logistics campus read-only APIs:
//! - 93001 Campus Phonebook (`phonebook_read`)
//! - Tsinghua Hospital Medicine Query (`hospital_medicine_read`)
//! - Tsinghua Library Electronic Resources Navigation (`ecollection_read`)
//! - 93001 Logistics Comprehensive Service (`logistics_read`)
//!
//! All HTTP traffic is routed through the runtime's shared [`CampusHttpTransport`].

use super::*;
use crate::{
    ecollection_read::{
        EcollectionAdapter, EcollectionAdapterError, EcollectionDatabaseCount,
        EcollectionDatabaseDetail, EcollectionDatabasePage, EcollectionDatabaseQuery,
        EcollectionDatabaseType, EcollectionJournalPage, EcollectionJournalQuery,
        EcollectionSubject, EcollectionToolItem, EcollectionTopbarItem,
    },
    hospital_medicine_read::{
        HospitalMedicineAdapter, HospitalMedicineAdapterError, HospitalMedicineCategory,
        HospitalMedicineItem,
    },
    logistics_read::{
        LogisticsAdapter, LogisticsAdapterError, LogisticsAuthSession, LogisticsDiningOrder,
        LogisticsDiningOrderCount, LogisticsDiningRule, LogisticsHotelInfo, LogisticsHotelOrder,
        LogisticsNotice, LogisticsPortalLink, LogisticsRepairDetail, LogisticsRepairOrder,
        LogisticsRepairPage, LogisticsRestaurant,
    },
    phonebook_read::{
        PhonebookAdapter, PhonebookAdapterError, PhonebookEntry, PhonebookSubUnit,
        PhonebookTopUnit,
    },
};

#[cfg_attr(feature = "ffi-bridge", frb(ignore))]
impl CampusRuntime {
    fn phonebook_adapter(&self) -> PhonebookAdapter {
        PhonebookAdapter::new(self.shared_transport())
    }

    fn hospital_medicine_adapter(&self) -> HospitalMedicineAdapter {
        HospitalMedicineAdapter::new(self.shared_transport())
    }

    fn ecollection_adapter(&self) -> EcollectionAdapter {
        EcollectionAdapter::new(self.shared_transport())
    }

    fn logistics_adapter(&self) -> LogisticsAdapter {
        LogisticsAdapter::new(self.shared_transport())
    }

    // -----------------------------------------------------------------------
    // 93001 Phonebook (校内电话查号)
    // -----------------------------------------------------------------------

    /// Lists all top-level campus phonebook units.
    pub async fn phonebook_top_units(&self) -> Result<Vec<PhonebookTopUnit>, PhonebookAdapterError> {
        self.phonebook_adapter().list_top_units().await
    }

    /// Lists sub-units belonging to a top-level campus unit.
    pub async fn phonebook_sub_units(
        &self,
        one_company_name: &str,
    ) -> Result<Vec<PhonebookSubUnit>, PhonebookAdapterError> {
        self.phonebook_adapter()
            .list_sub_units(one_company_name)
            .await
    }

    /// Searches phonebook entries by company alias keyword (with optional `campusCard`).
    pub async fn phonebook_search(
        &self,
        query: &str,
        campus_card: Option<&str>,
    ) -> Result<Vec<PhonebookEntry>, PhonebookAdapterError> {
        self.phonebook_adapter()
            .search_by_alias(query, campus_card)
            .await
    }

    /// Lists phonebook entries for a top-level unit and optional sub-unit.
    pub async fn phonebook_entries_by_unit(
        &self,
        one_company_name: &str,
        two_company_name: Option<&str>,
        campus_card: Option<&str>,
    ) -> Result<Vec<PhonebookEntry>, PhonebookAdapterError> {
        self.phonebook_adapter()
            .list_by_unit(one_company_name, two_company_name, campus_card)
            .await
    }

    // -----------------------------------------------------------------------
    // Tsinghua Hospital Medicine Query (校医院药品查询)
    // -----------------------------------------------------------------------

    /// Searches Tsinghua Hospital medicines by name substring, category (`bm`), and 1-indexed page.
    pub async fn hospital_search_medicines(
        &self,
        query: &str,
        category: HospitalMedicineCategory,
        page: u32,
    ) -> Result<Vec<HospitalMedicineItem>, HospitalMedicineAdapterError> {
        self.hospital_medicine_adapter()
            .search_medicines(query, category, page)
            .await
    }

    // -----------------------------------------------------------------------
    // Library Electronic Resources Navigation (图书馆电子资源导航)
    // -----------------------------------------------------------------------

    /// Lists or searches library electronic journals.
    pub async fn ecollection_list_journals(
        &self,
        query: &EcollectionJournalQuery,
    ) -> Result<EcollectionJournalPage, EcollectionAdapterError> {
        self.ecollection_adapter().list_journals(query).await
    }

    /// Lists electronic journal subject categories.
    pub async fn ecollection_journal_subjects(
        &self,
    ) -> Result<Vec<EcollectionSubject>, EcollectionAdapterError> {
        self.ecollection_adapter().list_journal_subjects().await
    }

    /// Lists electronic journal guide topbar items.
    pub async fn ecollection_journal_topbar(
        &self,
    ) -> Result<Vec<EcollectionTopbarItem>, EcollectionAdapterError> {
        self.ecollection_adapter().list_journal_topbar().await
    }

    /// Lists or searches library electronic databases by letter/filters.
    pub async fn ecollection_select_databases(
        &self,
        query: &EcollectionDatabaseQuery,
    ) -> Result<EcollectionDatabasePage, EcollectionAdapterError> {
        self.ecollection_adapter()
            .select_databases_by_letter(query)
            .await
    }

    /// Fetches detailed metadata and description for one electronic database.
    pub async fn ecollection_database_detail(
        &self,
        mmsid: &str,
    ) -> Result<EcollectionDatabaseDetail, EcollectionAdapterError> {
        self.ecollection_adapter().view_database_desc(mmsid).await
    }

    /// Lists electronic database resource types.
    pub async fn ecollection_database_types(
        &self,
    ) -> Result<Vec<EcollectionDatabaseType>, EcollectionAdapterError> {
        self.ecollection_adapter().list_database_types().await
    }

    /// Lists electronic database subject categories.
    pub async fn ecollection_database_subjects(
        &self,
    ) -> Result<Vec<EcollectionSubject>, EcollectionAdapterError> {
        self.ecollection_adapter().list_database_subjects().await
    }

    /// Lists electronic database guide helper tools.
    pub async fn ecollection_database_tools(
        &self,
    ) -> Result<Vec<EcollectionToolItem>, EcollectionAdapterError> {
        self.ecollection_adapter().list_database_tools().await
    }

    /// Fetches view/click counters for one electronic database by `mmsid`.
    pub async fn ecollection_database_count(
        &self,
        mmsid: &str,
    ) -> Result<EcollectionDatabaseCount, EcollectionAdapterError> {
        self.ecollection_adapter().get_database_count(mmsid).await
    }

    // -----------------------------------------------------------------------
    // 93001 Logistics Comprehensive Service (后勤综合服务)
    // -----------------------------------------------------------------------

    /// Fetches public 93001 logistics portal links (unauthenticated).
    pub async fn logistics_portal_urls(
        &self,
    ) -> Result<Vec<LogisticsPortalLink>, LogisticsAdapterError> {
        self.logistics_adapter().get_portal_urls().await
    }

    /// Fetches public 93001 logistics portal notices (unauthenticated).
    pub async fn logistics_portal_notices(
        &self,
    ) -> Result<Vec<LogisticsNotice>, LogisticsAdapterError> {
        self.logistics_adapter().list_portal_notices().await
    }

    /// Authenticates with 93001 logistics using phone + password (`POST /logistics/loginWz`).
    pub async fn logistics_login(
        &self,
        phone: &str,
        password: &str,
    ) -> Result<LogisticsAuthSession, LogisticsAdapterError> {
        self.logistics_adapter()
            .login_with_phone_password(phone, password)
            .await
    }

    /// Lists repair records using an authenticated `Admin-Token`.
    pub async fn logistics_repairs(
        &self,
        token: &str,
        page_num: Option<u32>,
        page_size: Option<u32>,
    ) -> Result<LogisticsRepairPage, LogisticsAdapterError> {
        self.logistics_adapter()
            .list_repairs(token, page_num, page_size)
            .await
    }

    /// Lists user repair orders using an authenticated `Admin-Token`.
    pub async fn logistics_repair_orders(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsRepairOrder>, LogisticsAdapterError> {
        self.logistics_adapter().list_repair_orders(token).await
    }

    /// Fetches detail for one repair record using an authenticated `Admin-Token`.
    pub async fn logistics_repair_detail(
        &self,
        token: &str,
        repair_id: &str,
    ) -> Result<LogisticsRepairDetail, LogisticsAdapterError> {
        self.logistics_adapter()
            .get_repair_detail(token, repair_id)
            .await
    }

    /// Lists dining restaurants using an authenticated `Admin-Token`.
    pub async fn logistics_restaurants(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsRestaurant>, LogisticsAdapterError> {
        self.logistics_adapter().list_restaurants(token).await
    }

    /// Lists dining booking rules using an authenticated `Admin-Token`.
    pub async fn logistics_dining_rules(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsDiningRule>, LogisticsAdapterError> {
        self.logistics_adapter().list_dining_rules(token).await
    }

    /// Fetches dining order counts using an authenticated `Admin-Token`.
    pub async fn logistics_dining_order_num(
        &self,
        token: &str,
    ) -> Result<LogisticsDiningOrderCount, LogisticsAdapterError> {
        self.logistics_adapter().get_dining_order_num(token).await
    }

    /// Lists user dining/venue orders using an authenticated `Admin-Token`.
    pub async fn logistics_dining_orders(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsDiningOrder>, LogisticsAdapterError> {
        self.logistics_adapter().list_dining_orders(token).await
    }

    /// Lists campus guest rooms/hotels using an authenticated `Admin-Token`.
    pub async fn logistics_hotels(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsHotelInfo>, LogisticsAdapterError> {
        self.logistics_adapter().list_hotels(token).await
    }

    /// Lists user guest-room orders using an authenticated `Admin-Token`.
    pub async fn logistics_hotel_orders(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsHotelOrder>, LogisticsAdapterError> {
        self.logistics_adapter().list_hotel_orders(token).await
    }
}
