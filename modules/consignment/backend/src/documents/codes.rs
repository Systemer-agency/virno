//! The marker types of the document types of the module: the code of a type is `X::CODE`, a
//! reference to a document of the type is `Ref<X>`.

use engine::typed::Kind;

engine::document_kind!(
    /// «Передача на комісію».
    pub ConsignmentTransfer = "consignment.transfer"
);
engine::document_kind!(
    /// «Звіт комісіонера».
    pub ConsignmentReport = "consignment.report"
);
engine::document_kind!(
    /// «Повернення від комісіонера».
    pub ConsignmentReturn = "consignment.return"
);
engine::document_kind!(
    /// «Передача в переробку».
    pub ProcessingTransfer = "consignment.processing_transfer"
);
engine::document_kind!(
    /// «Надходження з переробки».
    pub ProcessingReceipt = "consignment.processing_receipt"
);
engine::document_kind!(
    /// «Повернення матеріалів з переробки».
    pub ProcessingReturn = "consignment.processing_return"
);
engine::document_kind!(
    /// «Списання запасів у комісіонера (переробника)».
    pub AgentStockWriteoff = "consignment.agent_stock_writeoff"
);

/// Every document type of the module, in registration order.
pub const TYPES: &[&str] = &[
    ConsignmentTransfer::CODE,
    ConsignmentReport::CODE,
    ConsignmentReturn::CODE,
    ProcessingTransfer::CODE,
    ProcessingReceipt::CODE,
    ProcessingReturn::CODE,
    AgentStockWriteoff::CODE,
];
