{-# LANGUAGE DeriveGeneric, TypeFamilies #-} 
data family Bar a; data instance Bar Foo = Foo deriving Generic
