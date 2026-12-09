{-# LANGUAGE TemplateHaskell, TypeFamilies #-}
module M where
class Cls a where
    type Typ a
    type qualified Typ a = Maybe
