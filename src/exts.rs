// Generated from GHC.Internal.LanguageExtensions (ghc-lib-parser 9.12, and
// the two extensions that ghc-lib-parser 9.14 adds at the end).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
#[repr(u8)]
pub enum Ext {
    Cpp,
    OverlappingInstances,
    UndecidableInstances,
    IncoherentInstances,
    UndecidableSuperClasses,
    MonomorphismRestriction,
    MonoLocalBinds,
    DeepSubsumption,
    RelaxedPolyRec,
    ExtendedDefaultRules,
    NamedDefaults,
    ForeignFunctionInterface,
    UnliftedFFITypes,
    InterruptibleFFI,
    CApiFFI,
    GHCForeignImportPrim,
    JavaScriptFFI,
    ParallelArrays,
    Arrows,
    TemplateHaskell,
    TemplateHaskellQuotes,
    QualifiedDo,
    QuasiQuotes,
    ImplicitParams,
    ImplicitPrelude,
    ScopedTypeVariables,
    AllowAmbiguousTypes,
    UnboxedTuples,
    UnboxedSums,
    UnliftedNewtypes,
    UnliftedDatatypes,
    BangPatterns,
    TypeFamilies,
    TypeFamilyDependencies,
    TypeInType,
    OverloadedStrings,
    OverloadedLists,
    NumDecimals,
    DisambiguateRecordFields,
    RecordWildCards,
    NamedFieldPuns,
    ViewPatterns,
    OrPatterns,
    GADTs,
    GADTSyntax,
    NPlusKPatterns,
    DoAndIfThenElse,
    BlockArguments,
    RebindableSyntax,
    ConstraintKinds,
    PolyKinds,
    DataKinds,
    TypeData,
    InstanceSigs,
    ApplicativeDo,
    LinearTypes,
    RequiredTypeArguments,
    StandaloneDeriving,
    DeriveDataTypeable,
    AutoDeriveTypeable,
    DeriveFunctor,
    DeriveTraversable,
    DeriveFoldable,
    DeriveGeneric,
    DefaultSignatures,
    DeriveAnyClass,
    DeriveLift,
    DerivingStrategies,
    DerivingVia,
    TypeSynonymInstances,
    FlexibleContexts,
    FlexibleInstances,
    ConstrainedClassMethods,
    MultiParamTypeClasses,
    NullaryTypeClasses,
    FunctionalDependencies,
    UnicodeSyntax,
    ExistentialQuantification,
    MagicHash,
    EmptyDataDecls,
    KindSignatures,
    RoleAnnotations,
    ParallelListComp,
    TransformListComp,
    MonadComprehensions,
    GeneralizedNewtypeDeriving,
    RecursiveDo,
    PostfixOperators,
    TupleSections,
    PatternGuards,
    LiberalTypeSynonyms,
    RankNTypes,
    ImpredicativeTypes,
    TypeOperators,
    ExplicitNamespaces,
    PackageImports,
    ExplicitForAll,
    AlternativeLayoutRule,
    AlternativeLayoutRuleTransitional,
    DatatypeContexts,
    NondecreasingIndentation,
    RelaxedLayout,
    TraditionalRecordSyntax,
    LambdaCase,
    MultiWayIf,
    BinaryLiterals,
    NegativeLiterals,
    HexFloatLiterals,
    DuplicateRecordFields,
    OverloadedLabels,
    EmptyCase,
    PatternSynonyms,
    PartialTypeSignatures,
    NamedWildCards,
    StaticPointers,
    TypeApplications,
    Strict,
    StrictData,
    EmptyDataDeriving,
    NumericUnderscores,
    QuantifiedConstraints,
    StarIsType,
    ImportQualifiedPost,
    CUSKs,
    StandaloneKindSignatures,
    LexicalNegation,
    FieldSelectors,
    OverloadedRecordDot,
    OverloadedRecordUpdate,
    TypeAbstractions,
    ExtendedLiterals,
    ListTuplePuns,
    MultilineStrings,
    ExplicitLevelImports,
    ImplicitStagePersistence,
}
/// The number of extensions of GHC 9.12.
pub const NUM_EXTS_912: usize = 133;
pub const NUM_EXTS: usize = 135;
/// Every extension, in GHC's order. GHC 9.12 has the first
/// [`NUM_EXTS_912`].
pub const ALL_EXTS: [Ext; NUM_EXTS] = [
    Ext::Cpp,
    Ext::OverlappingInstances,
    Ext::UndecidableInstances,
    Ext::IncoherentInstances,
    Ext::UndecidableSuperClasses,
    Ext::MonomorphismRestriction,
    Ext::MonoLocalBinds,
    Ext::DeepSubsumption,
    Ext::RelaxedPolyRec,
    Ext::ExtendedDefaultRules,
    Ext::NamedDefaults,
    Ext::ForeignFunctionInterface,
    Ext::UnliftedFFITypes,
    Ext::InterruptibleFFI,
    Ext::CApiFFI,
    Ext::GHCForeignImportPrim,
    Ext::JavaScriptFFI,
    Ext::ParallelArrays,
    Ext::Arrows,
    Ext::TemplateHaskell,
    Ext::TemplateHaskellQuotes,
    Ext::QualifiedDo,
    Ext::QuasiQuotes,
    Ext::ImplicitParams,
    Ext::ImplicitPrelude,
    Ext::ScopedTypeVariables,
    Ext::AllowAmbiguousTypes,
    Ext::UnboxedTuples,
    Ext::UnboxedSums,
    Ext::UnliftedNewtypes,
    Ext::UnliftedDatatypes,
    Ext::BangPatterns,
    Ext::TypeFamilies,
    Ext::TypeFamilyDependencies,
    Ext::TypeInType,
    Ext::OverloadedStrings,
    Ext::OverloadedLists,
    Ext::NumDecimals,
    Ext::DisambiguateRecordFields,
    Ext::RecordWildCards,
    Ext::NamedFieldPuns,
    Ext::ViewPatterns,
    Ext::OrPatterns,
    Ext::GADTs,
    Ext::GADTSyntax,
    Ext::NPlusKPatterns,
    Ext::DoAndIfThenElse,
    Ext::BlockArguments,
    Ext::RebindableSyntax,
    Ext::ConstraintKinds,
    Ext::PolyKinds,
    Ext::DataKinds,
    Ext::TypeData,
    Ext::InstanceSigs,
    Ext::ApplicativeDo,
    Ext::LinearTypes,
    Ext::RequiredTypeArguments,
    Ext::StandaloneDeriving,
    Ext::DeriveDataTypeable,
    Ext::AutoDeriveTypeable,
    Ext::DeriveFunctor,
    Ext::DeriveTraversable,
    Ext::DeriveFoldable,
    Ext::DeriveGeneric,
    Ext::DefaultSignatures,
    Ext::DeriveAnyClass,
    Ext::DeriveLift,
    Ext::DerivingStrategies,
    Ext::DerivingVia,
    Ext::TypeSynonymInstances,
    Ext::FlexibleContexts,
    Ext::FlexibleInstances,
    Ext::ConstrainedClassMethods,
    Ext::MultiParamTypeClasses,
    Ext::NullaryTypeClasses,
    Ext::FunctionalDependencies,
    Ext::UnicodeSyntax,
    Ext::ExistentialQuantification,
    Ext::MagicHash,
    Ext::EmptyDataDecls,
    Ext::KindSignatures,
    Ext::RoleAnnotations,
    Ext::ParallelListComp,
    Ext::TransformListComp,
    Ext::MonadComprehensions,
    Ext::GeneralizedNewtypeDeriving,
    Ext::RecursiveDo,
    Ext::PostfixOperators,
    Ext::TupleSections,
    Ext::PatternGuards,
    Ext::LiberalTypeSynonyms,
    Ext::RankNTypes,
    Ext::ImpredicativeTypes,
    Ext::TypeOperators,
    Ext::ExplicitNamespaces,
    Ext::PackageImports,
    Ext::ExplicitForAll,
    Ext::AlternativeLayoutRule,
    Ext::AlternativeLayoutRuleTransitional,
    Ext::DatatypeContexts,
    Ext::NondecreasingIndentation,
    Ext::RelaxedLayout,
    Ext::TraditionalRecordSyntax,
    Ext::LambdaCase,
    Ext::MultiWayIf,
    Ext::BinaryLiterals,
    Ext::NegativeLiterals,
    Ext::HexFloatLiterals,
    Ext::DuplicateRecordFields,
    Ext::OverloadedLabels,
    Ext::EmptyCase,
    Ext::PatternSynonyms,
    Ext::PartialTypeSignatures,
    Ext::NamedWildCards,
    Ext::StaticPointers,
    Ext::TypeApplications,
    Ext::Strict,
    Ext::StrictData,
    Ext::EmptyDataDeriving,
    Ext::NumericUnderscores,
    Ext::QuantifiedConstraints,
    Ext::StarIsType,
    Ext::ImportQualifiedPost,
    Ext::CUSKs,
    Ext::StandaloneKindSignatures,
    Ext::LexicalNegation,
    Ext::FieldSelectors,
    Ext::OverloadedRecordDot,
    Ext::OverloadedRecordUpdate,
    Ext::TypeAbstractions,
    Ext::ExtendedLiterals,
    Ext::ListTuplePuns,
    Ext::MultilineStrings,
    Ext::ExplicitLevelImports,
    Ext::ImplicitStagePersistence,
];

/// The extensions of the GHC version of the run, in GHC's order.
pub fn all_exts() -> &'static [Ext] {
    if crate::ghc::is_914() {
        &ALL_EXTS
    } else {
        &ALL_EXTS[..NUM_EXTS_912]
    }
}
impl Ext {
    /// The constructor name, as Haskell's `show` gives it.
    pub fn show(self) -> &'static str {
        match self {
            Ext::Cpp => "Cpp",
            Ext::OverlappingInstances => "OverlappingInstances",
            Ext::UndecidableInstances => "UndecidableInstances",
            Ext::IncoherentInstances => "IncoherentInstances",
            Ext::UndecidableSuperClasses => "UndecidableSuperClasses",
            Ext::MonomorphismRestriction => "MonomorphismRestriction",
            Ext::MonoLocalBinds => "MonoLocalBinds",
            Ext::DeepSubsumption => "DeepSubsumption",
            Ext::RelaxedPolyRec => "RelaxedPolyRec",
            Ext::ExtendedDefaultRules => "ExtendedDefaultRules",
            Ext::NamedDefaults => "NamedDefaults",
            Ext::ForeignFunctionInterface => "ForeignFunctionInterface",
            Ext::UnliftedFFITypes => "UnliftedFFITypes",
            Ext::InterruptibleFFI => "InterruptibleFFI",
            Ext::CApiFFI => "CApiFFI",
            Ext::GHCForeignImportPrim => "GHCForeignImportPrim",
            Ext::JavaScriptFFI => "JavaScriptFFI",
            Ext::ParallelArrays => "ParallelArrays",
            Ext::Arrows => "Arrows",
            Ext::TemplateHaskell => "TemplateHaskell",
            Ext::TemplateHaskellQuotes => "TemplateHaskellQuotes",
            Ext::QualifiedDo => "QualifiedDo",
            Ext::QuasiQuotes => "QuasiQuotes",
            Ext::ImplicitParams => "ImplicitParams",
            Ext::ImplicitPrelude => "ImplicitPrelude",
            Ext::ScopedTypeVariables => "ScopedTypeVariables",
            Ext::AllowAmbiguousTypes => "AllowAmbiguousTypes",
            Ext::UnboxedTuples => "UnboxedTuples",
            Ext::UnboxedSums => "UnboxedSums",
            Ext::UnliftedNewtypes => "UnliftedNewtypes",
            Ext::UnliftedDatatypes => "UnliftedDatatypes",
            Ext::BangPatterns => "BangPatterns",
            Ext::TypeFamilies => "TypeFamilies",
            Ext::TypeFamilyDependencies => "TypeFamilyDependencies",
            Ext::TypeInType => "TypeInType",
            Ext::OverloadedStrings => "OverloadedStrings",
            Ext::OverloadedLists => "OverloadedLists",
            Ext::NumDecimals => "NumDecimals",
            Ext::DisambiguateRecordFields => "DisambiguateRecordFields",
            Ext::RecordWildCards => "RecordWildCards",
            Ext::NamedFieldPuns => "NamedFieldPuns",
            Ext::ViewPatterns => "ViewPatterns",
            Ext::OrPatterns => "OrPatterns",
            Ext::GADTs => "GADTs",
            Ext::GADTSyntax => "GADTSyntax",
            Ext::NPlusKPatterns => "NPlusKPatterns",
            Ext::DoAndIfThenElse => "DoAndIfThenElse",
            Ext::BlockArguments => "BlockArguments",
            Ext::RebindableSyntax => "RebindableSyntax",
            Ext::ConstraintKinds => "ConstraintKinds",
            Ext::PolyKinds => "PolyKinds",
            Ext::DataKinds => "DataKinds",
            Ext::TypeData => "TypeData",
            Ext::InstanceSigs => "InstanceSigs",
            Ext::ApplicativeDo => "ApplicativeDo",
            Ext::LinearTypes => "LinearTypes",
            Ext::RequiredTypeArguments => "RequiredTypeArguments",
            Ext::StandaloneDeriving => "StandaloneDeriving",
            Ext::DeriveDataTypeable => "DeriveDataTypeable",
            Ext::AutoDeriveTypeable => "AutoDeriveTypeable",
            Ext::DeriveFunctor => "DeriveFunctor",
            Ext::DeriveTraversable => "DeriveTraversable",
            Ext::DeriveFoldable => "DeriveFoldable",
            Ext::DeriveGeneric => "DeriveGeneric",
            Ext::DefaultSignatures => "DefaultSignatures",
            Ext::DeriveAnyClass => "DeriveAnyClass",
            Ext::DeriveLift => "DeriveLift",
            Ext::DerivingStrategies => "DerivingStrategies",
            Ext::DerivingVia => "DerivingVia",
            Ext::TypeSynonymInstances => "TypeSynonymInstances",
            Ext::FlexibleContexts => "FlexibleContexts",
            Ext::FlexibleInstances => "FlexibleInstances",
            Ext::ConstrainedClassMethods => "ConstrainedClassMethods",
            Ext::MultiParamTypeClasses => "MultiParamTypeClasses",
            Ext::NullaryTypeClasses => "NullaryTypeClasses",
            Ext::FunctionalDependencies => "FunctionalDependencies",
            Ext::UnicodeSyntax => "UnicodeSyntax",
            Ext::ExistentialQuantification => "ExistentialQuantification",
            Ext::MagicHash => "MagicHash",
            Ext::EmptyDataDecls => "EmptyDataDecls",
            Ext::KindSignatures => "KindSignatures",
            Ext::RoleAnnotations => "RoleAnnotations",
            Ext::ParallelListComp => "ParallelListComp",
            Ext::TransformListComp => "TransformListComp",
            Ext::MonadComprehensions => "MonadComprehensions",
            Ext::GeneralizedNewtypeDeriving => "GeneralizedNewtypeDeriving",
            Ext::RecursiveDo => "RecursiveDo",
            Ext::PostfixOperators => "PostfixOperators",
            Ext::TupleSections => "TupleSections",
            Ext::PatternGuards => "PatternGuards",
            Ext::LiberalTypeSynonyms => "LiberalTypeSynonyms",
            Ext::RankNTypes => "RankNTypes",
            Ext::ImpredicativeTypes => "ImpredicativeTypes",
            Ext::TypeOperators => "TypeOperators",
            Ext::ExplicitNamespaces => "ExplicitNamespaces",
            Ext::PackageImports => "PackageImports",
            Ext::ExplicitForAll => "ExplicitForAll",
            Ext::AlternativeLayoutRule => "AlternativeLayoutRule",
            Ext::AlternativeLayoutRuleTransitional => "AlternativeLayoutRuleTransitional",
            Ext::DatatypeContexts => "DatatypeContexts",
            Ext::NondecreasingIndentation => "NondecreasingIndentation",
            Ext::RelaxedLayout => "RelaxedLayout",
            Ext::TraditionalRecordSyntax => "TraditionalRecordSyntax",
            Ext::LambdaCase => "LambdaCase",
            Ext::MultiWayIf => "MultiWayIf",
            Ext::BinaryLiterals => "BinaryLiterals",
            Ext::NegativeLiterals => "NegativeLiterals",
            Ext::HexFloatLiterals => "HexFloatLiterals",
            Ext::DuplicateRecordFields => "DuplicateRecordFields",
            Ext::OverloadedLabels => "OverloadedLabels",
            Ext::EmptyCase => "EmptyCase",
            Ext::PatternSynonyms => "PatternSynonyms",
            Ext::PartialTypeSignatures => "PartialTypeSignatures",
            Ext::NamedWildCards => "NamedWildCards",
            Ext::StaticPointers => "StaticPointers",
            Ext::TypeApplications => "TypeApplications",
            Ext::Strict => "Strict",
            Ext::StrictData => "StrictData",
            Ext::EmptyDataDeriving => "EmptyDataDeriving",
            Ext::NumericUnderscores => "NumericUnderscores",
            Ext::QuantifiedConstraints => "QuantifiedConstraints",
            Ext::StarIsType => "StarIsType",
            Ext::ImportQualifiedPost => "ImportQualifiedPost",
            Ext::CUSKs => "CUSKs",
            Ext::StandaloneKindSignatures => "StandaloneKindSignatures",
            Ext::LexicalNegation => "LexicalNegation",
            Ext::FieldSelectors => "FieldSelectors",
            Ext::OverloadedRecordDot => "OverloadedRecordDot",
            Ext::OverloadedRecordUpdate => "OverloadedRecordUpdate",
            Ext::TypeAbstractions => "TypeAbstractions",
            Ext::ExtendedLiterals => "ExtendedLiterals",
            Ext::ListTuplePuns => "ListTuplePuns",
            Ext::MultilineStrings => "MultilineStrings",
            Ext::ExplicitLevelImports => "ExplicitLevelImports",
            Ext::ImplicitStagePersistence => "ImplicitStagePersistence",
        }
    }
    /// The flag name, as GHC's `extensionName` gives it.
    pub fn flag_name(self) -> &'static str {
        match self {
            Ext::Cpp => "CPP",
            Ext::OverlappingInstances => "OverlappingInstances",
            Ext::UndecidableInstances => "UndecidableInstances",
            Ext::IncoherentInstances => "IncoherentInstances",
            Ext::UndecidableSuperClasses => "UndecidableSuperClasses",
            Ext::MonomorphismRestriction => "MonomorphismRestriction",
            Ext::MonoLocalBinds => "MonoLocalBinds",
            Ext::DeepSubsumption => "DeepSubsumption",
            Ext::RelaxedPolyRec => "RelaxedPolyRec",
            Ext::ExtendedDefaultRules => "ExtendedDefaultRules",
            Ext::NamedDefaults => "NamedDefaults",
            Ext::ForeignFunctionInterface => "ForeignFunctionInterface",
            Ext::UnliftedFFITypes => "UnliftedFFITypes",
            Ext::InterruptibleFFI => "InterruptibleFFI",
            Ext::CApiFFI => "CApiFFI",
            Ext::GHCForeignImportPrim => "GHCForeignImportPrim",
            Ext::JavaScriptFFI => "JavaScriptFFI",
            Ext::ParallelArrays => "ParallelArrays",
            Ext::Arrows => "Arrows",
            Ext::TemplateHaskell => "TemplateHaskell",
            Ext::TemplateHaskellQuotes => "TemplateHaskellQuotes",
            Ext::QualifiedDo => "QualifiedDo",
            Ext::QuasiQuotes => "QuasiQuotes",
            Ext::ImplicitParams => "ImplicitParams",
            Ext::ImplicitPrelude => "ImplicitPrelude",
            Ext::ScopedTypeVariables => "ScopedTypeVariables",
            Ext::AllowAmbiguousTypes => "AllowAmbiguousTypes",
            Ext::UnboxedTuples => "UnboxedTuples",
            Ext::UnboxedSums => "UnboxedSums",
            Ext::UnliftedNewtypes => "UnliftedNewtypes",
            Ext::UnliftedDatatypes => "UnliftedDatatypes",
            Ext::BangPatterns => "BangPatterns",
            Ext::TypeFamilies => "TypeFamilies",
            Ext::TypeFamilyDependencies => "TypeFamilyDependencies",
            Ext::TypeInType => "TypeInType",
            Ext::OverloadedStrings => "OverloadedStrings",
            Ext::OverloadedLists => "OverloadedLists",
            Ext::NumDecimals => "NumDecimals",
            Ext::DisambiguateRecordFields => "DisambiguateRecordFields",
            Ext::RecordWildCards => "RecordWildCards",
            Ext::NamedFieldPuns => "NamedFieldPuns",
            Ext::ViewPatterns => "ViewPatterns",
            Ext::OrPatterns => "OrPatterns",
            Ext::GADTs => "GADTs",
            Ext::GADTSyntax => "GADTSyntax",
            Ext::NPlusKPatterns => "NPlusKPatterns",
            Ext::DoAndIfThenElse => "DoAndIfThenElse",
            Ext::BlockArguments => "BlockArguments",
            Ext::RebindableSyntax => "RebindableSyntax",
            Ext::ConstraintKinds => "ConstraintKinds",
            Ext::PolyKinds => "PolyKinds",
            Ext::DataKinds => "DataKinds",
            Ext::TypeData => "TypeData",
            Ext::InstanceSigs => "InstanceSigs",
            Ext::ApplicativeDo => "ApplicativeDo",
            Ext::LinearTypes => "LinearTypes",
            Ext::RequiredTypeArguments => "RequiredTypeArguments",
            Ext::StandaloneDeriving => "StandaloneDeriving",
            Ext::DeriveDataTypeable => "DeriveDataTypeable",
            Ext::AutoDeriveTypeable => "AutoDeriveTypeable",
            Ext::DeriveFunctor => "DeriveFunctor",
            Ext::DeriveTraversable => "DeriveTraversable",
            Ext::DeriveFoldable => "DeriveFoldable",
            Ext::DeriveGeneric => "DeriveGeneric",
            Ext::DefaultSignatures => "DefaultSignatures",
            Ext::DeriveAnyClass => "DeriveAnyClass",
            Ext::DeriveLift => "DeriveLift",
            Ext::DerivingStrategies => "DerivingStrategies",
            Ext::DerivingVia => "DerivingVia",
            Ext::TypeSynonymInstances => "TypeSynonymInstances",
            Ext::FlexibleContexts => "FlexibleContexts",
            Ext::FlexibleInstances => "FlexibleInstances",
            Ext::ConstrainedClassMethods => "ConstrainedClassMethods",
            Ext::MultiParamTypeClasses => "MultiParamTypeClasses",
            Ext::NullaryTypeClasses => "NullaryTypeClasses",
            Ext::FunctionalDependencies => "FunctionalDependencies",
            Ext::UnicodeSyntax => "UnicodeSyntax",
            Ext::ExistentialQuantification => "ExistentialQuantification",
            Ext::MagicHash => "MagicHash",
            Ext::EmptyDataDecls => "EmptyDataDecls",
            Ext::KindSignatures => "KindSignatures",
            Ext::RoleAnnotations => "RoleAnnotations",
            Ext::ParallelListComp => "ParallelListComp",
            Ext::TransformListComp => "TransformListComp",
            Ext::MonadComprehensions => "MonadComprehensions",
            Ext::GeneralizedNewtypeDeriving => "GeneralizedNewtypeDeriving",
            Ext::RecursiveDo => "RecursiveDo",
            Ext::PostfixOperators => "PostfixOperators",
            Ext::TupleSections => "TupleSections",
            Ext::PatternGuards => "PatternGuards",
            Ext::LiberalTypeSynonyms => "LiberalTypeSynonyms",
            Ext::RankNTypes => "RankNTypes",
            Ext::ImpredicativeTypes => "ImpredicativeTypes",
            Ext::TypeOperators => "TypeOperators",
            Ext::ExplicitNamespaces => "ExplicitNamespaces",
            Ext::PackageImports => "PackageImports",
            Ext::ExplicitForAll => "ExplicitForAll",
            Ext::AlternativeLayoutRule => "AlternativeLayoutRule",
            Ext::AlternativeLayoutRuleTransitional => "AlternativeLayoutRuleTransitional",
            Ext::DatatypeContexts => "DatatypeContexts",
            Ext::NondecreasingIndentation => "NondecreasingIndentation",
            Ext::RelaxedLayout => "RelaxedLayout",
            Ext::TraditionalRecordSyntax => "TraditionalRecordSyntax",
            Ext::LambdaCase => "LambdaCase",
            Ext::MultiWayIf => "MultiWayIf",
            Ext::BinaryLiterals => "BinaryLiterals",
            Ext::NegativeLiterals => "NegativeLiterals",
            Ext::HexFloatLiterals => "HexFloatLiterals",
            Ext::DuplicateRecordFields => "DuplicateRecordFields",
            Ext::OverloadedLabels => "OverloadedLabels",
            Ext::EmptyCase => "EmptyCase",
            Ext::PatternSynonyms => "PatternSynonyms",
            Ext::PartialTypeSignatures => "PartialTypeSignatures",
            Ext::NamedWildCards => "NamedWildCards",
            Ext::StaticPointers => "StaticPointers",
            Ext::TypeApplications => "TypeApplications",
            Ext::Strict => "Strict",
            Ext::StrictData => "StrictData",
            Ext::EmptyDataDeriving => "EmptyDataDeriving",
            Ext::NumericUnderscores => "NumericUnderscores",
            Ext::QuantifiedConstraints => "QuantifiedConstraints",
            Ext::StarIsType => "StarIsType",
            Ext::ImportQualifiedPost => "ImportQualifiedPost",
            Ext::CUSKs => "CUSKs",
            Ext::StandaloneKindSignatures => "StandaloneKindSignatures",
            Ext::LexicalNegation => "LexicalNegation",
            Ext::FieldSelectors => "FieldSelectors",
            Ext::OverloadedRecordDot => "OverloadedRecordDot",
            Ext::OverloadedRecordUpdate => "OverloadedRecordUpdate",
            Ext::TypeAbstractions => "TypeAbstractions",
            Ext::ExtendedLiterals => "ExtendedLiterals",
            Ext::ListTuplePuns => "ListTuplePuns",
            Ext::MultilineStrings => "MultilineStrings",
            Ext::ExplicitLevelImports => "ExplicitLevelImports",
            Ext::ImplicitStagePersistence => "ImplicitStagePersistence",
        }
    }
}

/// A set of extensions.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ExtSet(pub [u64; 3]);

impl ExtSet {
    pub fn empty() -> ExtSet {
        ExtSet([0; 3])
    }
    #[inline]
    pub fn has(&self, e: Ext) -> bool {
        let i = e as usize;
        self.0[i / 64] & (1u64 << (i % 64)) != 0
    }
    #[inline]
    pub fn insert(&mut self, e: Ext) {
        let i = e as usize;
        self.0[i / 64] |= 1u64 << (i % 64);
    }
    #[inline]
    pub fn remove(&mut self, e: Ext) {
        let i = e as usize;
        self.0[i / 64] &= !(1u64 << (i % 64));
    }
    pub fn from_list(xs: &[Ext]) -> ExtSet {
        let mut s = ExtSet::empty();
        for x in xs {
            s.insert(*x);
        }
        s
    }
    pub fn iter(&self) -> impl Iterator<Item = Ext> + '_ {
        ALL_EXTS.iter().copied().filter(move |e| self.has(*e))
    }
}

/// GHC's `extensionAlternateNames` and `extensionDeprecatedNames`.
fn alternate_names(e: Ext) -> &'static [&'static str] {
    match e {
        Ext::GeneralizedNewtypeDeriving => &["GeneralisedNewtypeDeriving"],
        Ext::RankNTypes => &["Rank2Types", "PolymorphicComponents"],
        Ext::RecursiveDo => &["DoRec"],
        Ext::NamedFieldPuns => &["RecordPuns"],
        Ext::ScopedTypeVariables => &["PatternSignatures"],
        _ => &[],
    }
}

/// ghc-lib-parser-ex's `readExtension`: look a name up among GHC's flag names.
pub fn read_extension(s: &str) -> Option<Ext> {
    for e in all_exts().iter() {
        if e.flag_name() == s || alternate_names(*e).contains(&s) {
            return Some(*e);
        }
    }
    None
}

/// GHC's `impliedXFlags` for the GHC version of the run: (extension, turn
/// on?, implied extension).
pub fn implied_x_flags() -> &'static [(Ext, bool, Ext)] {
    if crate::ghc::is_914() {
        &IMPLIED_X_FLAGS_914
    } else {
        IMPLIED_X_FLAGS_912
    }
}

/// GHC 9.14's `impliedXFlags`: GHC 9.12's, and `MonadComprehensions` implies
/// `ParallelListComp` and `ExplicitLevelImports` turns off
/// `ImplicitStagePersistence`.
static IMPLIED_X_FLAGS_914: std::sync::LazyLock<Vec<(Ext, bool, Ext)>> = std::sync::LazyLock::new(|| {
    let mut v = IMPLIED_X_FLAGS_912.to_vec();
    let at = v.iter().position(|x| *x == (Ext::ParallelArrays, true, Ext::ParallelListComp)).map_or(v.len(), |k| k + 1);
    v.insert(at, (Ext::MonadComprehensions, true, Ext::ParallelListComp));
    v.push((Ext::ExplicitLevelImports, false, Ext::ImplicitStagePersistence));
    v
});

/// GHC 9.12's `impliedXFlags`.
const IMPLIED_X_FLAGS_912: &[(Ext, bool, Ext)] = &[
    (Ext::RankNTypes, true, Ext::ExplicitForAll),
    (Ext::QuantifiedConstraints, true, Ext::ExplicitForAll),
    (Ext::ScopedTypeVariables, true, Ext::ExplicitForAll),
    (Ext::LiberalTypeSynonyms, true, Ext::ExplicitForAll),
    (Ext::ExistentialQuantification, true, Ext::ExplicitForAll),
    (Ext::FlexibleInstances, true, Ext::TypeSynonymInstances),
    (Ext::FunctionalDependencies, true, Ext::MultiParamTypeClasses),
    (Ext::MultiParamTypeClasses, true, Ext::ConstrainedClassMethods),
    (Ext::TypeFamilyDependencies, true, Ext::TypeFamilies),
    (Ext::RebindableSyntax, false, Ext::ImplicitPrelude),
    (Ext::DerivingVia, true, Ext::DerivingStrategies),
    (Ext::GADTs, true, Ext::GADTSyntax),
    (Ext::GADTs, true, Ext::MonoLocalBinds),
    (Ext::TypeFamilies, true, Ext::MonoLocalBinds),
    (Ext::TypeFamilies, true, Ext::KindSignatures),
    (Ext::PolyKinds, true, Ext::KindSignatures),
    (Ext::TypeInType, true, Ext::DataKinds),
    (Ext::TypeInType, true, Ext::PolyKinds),
    (Ext::TypeInType, true, Ext::KindSignatures),
    (Ext::StandaloneKindSignatures, false, Ext::CUSKs),
    (Ext::AutoDeriveTypeable, true, Ext::DeriveDataTypeable),
    (Ext::TypeFamilies, true, Ext::ExplicitNamespaces),
    (Ext::TypeOperators, true, Ext::ExplicitNamespaces),
    (Ext::ImpredicativeTypes, true, Ext::RankNTypes),
    (Ext::RecordWildCards, true, Ext::DisambiguateRecordFields),
    (Ext::ParallelArrays, true, Ext::ParallelListComp),
    (Ext::JavaScriptFFI, true, Ext::InterruptibleFFI),
    (Ext::DeriveTraversable, true, Ext::DeriveFunctor),
    (Ext::DeriveTraversable, true, Ext::DeriveFoldable),
    (Ext::DuplicateRecordFields, true, Ext::DisambiguateRecordFields),
    (Ext::TemplateHaskell, true, Ext::TemplateHaskellQuotes),
    (Ext::Strict, true, Ext::StrictData),
    (Ext::UnboxedTuples, true, Ext::UnboxedSums),
    (Ext::UnliftedDatatypes, true, Ext::DataKinds),
    (Ext::UnliftedDatatypes, true, Ext::StandaloneKindSignatures),
    (Ext::LinearTypes, true, Ext::MonoLocalBinds),
];

struct ImplyTables {
    implies_on: [Vec<Ext>; NUM_EXTS],
    implies_off: [Vec<Ext>; NUM_EXTS],
    ordered_on: [Vec<Ext>; NUM_EXTS],
    ordered_off: [Vec<Ext>; NUM_EXTS],
    implied_enabled_by: [Vec<Ext>; NUM_EXTS],
}

fn build_imply_tables(flags: &[(Ext, bool, Ext)]) -> ImplyTables {
    let mut implies_on: [Vec<Ext>; NUM_EXTS] = std::array::from_fn(|_| Vec::new());
    let mut implies_off: [Vec<Ext>; NUM_EXTS] = std::array::from_fn(|_| Vec::new());
    let mut ordered_on: [Vec<Ext>; NUM_EXTS] = std::array::from_fn(|_| Vec::new());
    let mut ordered_off: [Vec<Ext>; NUM_EXTS] = std::array::from_fn(|_| Vec::new());
    for (a, b, c) in flags.iter().rev() {
        if *b {
            implies_on[*a as usize].push(*c);
        } else {
            implies_off[*a as usize].push(*c);
        }
    }
    for (a, b, c) in flags.iter() {
        if *b {
            ordered_on[*a as usize].push(*c);
        } else {
            ordered_off[*a as usize].push(*c);
        }
    }
    let mut keys: Vec<Ext> = flags.iter().map(|x| x.0).collect();
    keys.sort_by_key(|k| k.show());
    keys.dedup();
    let mut implied_enabled_by: [Vec<Ext>; NUM_EXTS] = std::array::from_fn(|_| Vec::new());
    for e in ALL_EXTS {
        let mut res = Vec::new();
        for &k in &keys {
            if implies_on[k as usize].contains(&e) {
                res.push(k);
            }
        }
        res.reverse();
        implied_enabled_by[e as usize] = res;
    }
    ImplyTables { implies_on, implies_off, ordered_on, ordered_off, implied_enabled_by }
}

fn imply_tables() -> &'static ImplyTables {
    static T912: std::sync::LazyLock<ImplyTables> = std::sync::LazyLock::new(|| build_imply_tables(IMPLIED_X_FLAGS_912));
    static T914: std::sync::LazyLock<ImplyTables> = std::sync::LazyLock::new(|| build_imply_tables(&IMPLIED_X_FLAGS_914));
    if crate::ghc::is_914() { &T914 } else { &T912 }
}

/// ghc-lib-parser-ex's `extensionImplications`, looked up for one
/// extension: (enabled, disabled). Built with `Map.fromListWith (<>)`, so
/// later entries come first.
pub fn extension_implies(e: Ext) -> (&'static [Ext], &'static [Ext]) {
    let t = imply_tables();
    (&t.implies_on[e as usize], &t.implies_off[e as usize])
}

/// The implications of an extension in `impliedXFlags` order.
pub fn extension_implies_ordered(e: Ext) -> (&'static [Ext], &'static [Ext]) {
    let t = imply_tables();
    (&t.ordered_on[e as usize], &t.ordered_off[e as usize])
}

/// Extensions that imply `e` is enabled.
pub fn extension_implied_enabled_by(e: Ext) -> &'static [Ext] {
    &imply_tables().implied_enabled_by[e as usize]
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Language {
    Haskell98,
    Haskell2010,
    GHC2021,
    GHC2024,
}

impl Language {
    pub fn read(s: &str) -> Option<Language> {
        match s {
            "Haskell98" => Some(Language::Haskell98),
            "Haskell2010" => Some(Language::Haskell2010),
            "GHC2021" => Some(Language::GHC2021),
            "GHC2024" => Some(Language::GHC2024),
            _ => None,
        }
    }
}

/// GHC's `languageExtensions`. GHC 9.14 adds `ImplicitStagePersistence` to
/// every language.
pub fn language_extensions(l: Option<Language>) -> Vec<Ext> {
    let mut v = language_extensions_912(l);
    if crate::ghc::is_914() {
        v.push(Ext::ImplicitStagePersistence);
    }
    v
}

fn language_extensions_912(l: Option<Language>) -> Vec<Ext> {
    use Ext::*;
    match l.unwrap_or(Language::GHC2021) {
        Language::Haskell98 => vec![
            ImplicitPrelude, StarIsType, CUSKs, MonomorphismRestriction, NPlusKPatterns,
            DatatypeContexts, TraditionalRecordSyntax, FieldSelectors, NondecreasingIndentation,
            DeepSubsumption, ListTuplePuns,
        ],
        Language::Haskell2010 => vec![
            ImplicitPrelude, StarIsType, CUSKs, MonomorphismRestriction, DatatypeContexts,
            TraditionalRecordSyntax, EmptyDataDecls, ForeignFunctionInterface, PatternGuards,
            DoAndIfThenElse, FieldSelectors, RelaxedPolyRec, DeepSubsumption, ListTuplePuns,
        ],
        Language::GHC2021 => ghc2021(),
        Language::GHC2024 => {
            let mut v = ghc2021();
            v.extend([
                DataKinds, DerivingStrategies, DisambiguateRecordFields, ExplicitNamespaces, GADTs,
                MonoLocalBinds, LambdaCase, RoleAnnotations,
            ]);
            v
        }
    }
}

fn ghc2021() -> Vec<Ext> {
    use Ext::*;
    vec![
        ImplicitPrelude, StarIsType, MonomorphismRestriction, TraditionalRecordSyntax,
        EmptyDataDecls, ForeignFunctionInterface, PatternGuards, DoAndIfThenElse, FieldSelectors,
        RelaxedPolyRec, ListTuplePuns, BangPatterns, BinaryLiterals, ConstrainedClassMethods,
        ConstraintKinds, DeriveDataTypeable, DeriveFoldable, DeriveFunctor, DeriveGeneric,
        DeriveLift, DeriveTraversable, EmptyCase, EmptyDataDeriving, ExistentialQuantification,
        ExplicitForAll, FlexibleContexts, FlexibleInstances, GADTSyntax,
        GeneralizedNewtypeDeriving, HexFloatLiterals, ImportQualifiedPost, InstanceSigs,
        KindSignatures, MultiParamTypeClasses, NamedFieldPuns, NamedWildCards,
        NumericUnderscores, PolyKinds, PostfixOperators, RankNTypes, ScopedTypeVariables,
        StandaloneDeriving, StandaloneKindSignatures, TupleSections, TypeApplications,
        TypeOperators, TypeSynonymInstances,
    ]
}

/// HLint's `badExtensions` and `reallyBadExtensions`.
pub fn really_bad_extensions() -> Vec<Ext> {
    use Ext::*;
    vec![
        TransformListComp, StaticPointers, AlternativeLayoutRule, NegativeLiterals, StarIsType,
        MonadComprehensions,
    ]
}

pub fn bad_extensions() -> Vec<Ext> {
    use Ext::*;
    let mut v = really_bad_extensions();
    v.extend([
        Arrows, UnboxedTuples, UnboxedSums, QuasiQuotes, RecursiveDo, LexicalNegation,
        OverloadedRecordDot, OverloadedRecordUpdate,
    ]);
    v
}

/// HLint's `defaultExtensions`: every extension except the bad ones.
pub fn default_extensions() -> Vec<Ext> {
    let bad = bad_extensions();
    all_exts().iter().copied().filter(|e| !bad.contains(e)).collect()
}

/// HLint's `configExtensions`.
pub fn config_extensions() -> Vec<Ext> {
    let bad = really_bad_extensions();
    all_exts().iter().copied().filter(|e| !bad.contains(e)).collect()
}

/// A GHC `DynFlags` extension state: the language and the list of
/// on/off modifications, flattened as `flattenExtensionFlags` does.
#[derive(Clone, Debug)]
pub struct ExtFlags {
    pub language: Option<Language>,
    pub mods: Vec<(bool, Ext)>,
}

impl ExtFlags {
    pub fn flatten(&self) -> ExtSet {
        let mut s = ExtSet::from_list(&language_extensions(self.language));
        // flattenExtensionFlags folds from the right over the list kept
        // newest-first, so the newest modification wins.
        for (on, e) in self.mods.iter() {
            if *on {
                s.insert(*e)
            } else {
                s.remove(*e)
            }
        }
        s
    }
}
