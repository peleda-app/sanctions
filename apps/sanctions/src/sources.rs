use sanctions_source::Source;
use sanctions_source_bodacc::BodaccSource;
use sanctions_source_ca::CaSource;
use sanctions_source_csl::CslSource;
use sanctions_source_eu::EuSource;
use sanctions_source_eu_annex::AnnexIvSource;
use sanctions_source_ofac::OfacSource;
use sanctions_source_uk::UkSource;
use sanctions_source_uk_ch::CompaniesHouseSource;
use sanctions_source_un::UnSource;
use sanctions_source_wb::WbSource;

pub(crate) fn all() -> Vec<Box<dyn Source>> {
    vec![
        Box::new(OfacSource::sdn()),
        Box::new(OfacSource::consolidated()),
        Box::new(EuSource::new()),
        Box::new(UkSource::new()),
        Box::new(CaSource::new()),
        Box::new(UnSource::new()),
        Box::new(CslSource::new()),
        Box::new(AnnexIvSource::new()),
        Box::new(WbSource::new()),
        Box::new(CompaniesHouseSource::new()),
        Box::new(BodaccSource::new()),
    ]
}
