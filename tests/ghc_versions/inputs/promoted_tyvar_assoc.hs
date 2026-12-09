{-# LANGUAGE TypeFamilies, DataKinds #-}
module M where
class C a where
  type A 'a
